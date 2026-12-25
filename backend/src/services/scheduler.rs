use std::collections::{HashMap, HashSet};
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Duration as ChronoDuration, Utc};
use laravel::config::Section;
use laravel::model::create;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;
use tokio::fs;

use crate::config::mion::Mion;
use crate::http::handlers::podcasts::{self, RefreshResult};
use crate::http::handlers::server_settings;
use crate::models::{Episode, EpisodeFile, PlaybackPosition, Podcast, PodcastSetting, ROLE_ADMIN, Subscription, User};
use crate::services::{backup, downloader};
use crate::support::api_error::ApiError;
use crate::support::download_naming;
use crate::support::media_storage::MediaStorage;
use crate::support::storage::{extension_from_media_type_or_url, resolve_path};

const MAX_AUTO_DOWNLOAD_PER_SHOW: u64 = 3;

#[derive(Default)]
struct AutoDownloadRule {
    limit: usize,
    min_duration: Option<i64>,
    max_duration: Option<i64>,
    exclude_keywords: Vec<String>,
}

fn add_auto_rule(rules: &mut HashMap<u64, AutoDownloadRule>, setting: &PodcastSetting) {
    let limit = setting
        .keep_latest
        .filter(|&v| v > 0)
        .and_then(|v| u64::try_from(v).ok())
        .unwrap_or(MAX_AUTO_DOWNLOAD_PER_SHOW)
        .min(MAX_AUTO_DOWNLOAD_PER_SHOW);
    let limit = usize::try_from(limit).unwrap_or(0);
    let rule = rules.entry(setting.podcast_id).or_default();
    rule.limit = rule.limit.max(limit);
    if let Some(min) = setting.min_duration_seconds.filter(|&v| v > 0) {
        rule.min_duration = Some(rule.min_duration.map_or(min, |existing| existing.min(min)));
    }
    if let Some(max) = setting.max_duration_seconds.filter(|&v| v > 0) {
        rule.max_duration = Some(rule.max_duration.map_or(max, |existing| existing.max(max)));
    }
    if let Some(raw) = setting.exclude_keywords.as_deref() {
        rule.exclude_keywords.extend(
            raw.split(',')
                .map(|value| value.trim().to_lowercase())
                .filter(|value| !value.is_empty()),
        );
    }
}

#[derive(Debug, Default, Serialize)]
pub struct MaintenanceReport {
    pub refreshed: usize,
    pub added_episodes: usize,
    pub queued: usize,
    pub downloaded: usize,
    pub cleaned_up: usize,
    pub backed_up: usize,
    pub errors: usize,
}

/// Runs a single maintenance pass: refreshes active RSS feeds, executes per-show
/// auto-downloads, and cleans up expired downloaded media files.
pub async fn run_maintenance_cycle(mion: &Mion) -> laravel::Result<MaintenanceReport> {
    let mut report = MaintenanceReport::default();
    let settings = server_settings::load_settings(mion).await;
    let exclude_keywords: Vec<String> = settings
        .exclude_keywords
        .split(',')
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .collect();
    let base_path = laravel::config().app.base_path.clone();
    let media_dir = resolve_path(&base_path, &mion.media_dir);
    let tmp_dir = media_dir.join(".tmp");
    let storage = MediaStorage::from_config(mion, &base_path)?;

    // 1. Refresh all podcasts that have at least one active subscription.
    let active_subs = Subscription::query()
        .filter(Subscription::deleted_at.is_null())
        .get()
        .await?;
    let active_podcast_ids: Vec<u64> = active_subs
        .iter()
        .map(|s| s.podcast_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    if !active_podcast_ids.is_empty() {
        let mut podcasts = Podcast::query()
            .filter(Podcast::id.is_in(active_podcast_ids) & Podcast::is_local.eq(false))
            .get()
            .await?;

        let now_seconds = laravel::now().timestamp().as_second();
        for podcast in &mut podcasts {
            if podcast.next_fetch_at.is_some_and(|next| next.as_second() > now_seconds) {
                continue;
            }
            match podcasts::refresh_podcast_record(podcast, mion.allow_private_urls, false).await? {
                RefreshResult::NotModified => {
                    report.refreshed += 1;
                }
                RefreshResult::Updated {
                    added_episodes,
                    added_episode_ids,
                } => {
                    report.refreshed += 1;
                    report.added_episodes += added_episodes;
                    if !added_episode_ids.is_empty() {
                        report.queued += podcasts::auto_queue_new_episodes(podcast.id, &added_episode_ids).await?;
                    }
                    if added_episodes > 0 {
                        let msg = format!("{}: +{added_episodes} new episode(s)", podcast.title);
                        server_settings::notify_webhook(mion, &settings, "new_episode", &msg).await;
                        crate::services::push::notify_new_episodes(mion, podcast, &added_episode_ids).await;
                    }
                }
                RefreshResult::Failed(err) => {
                    report.errors += 1;
                    let msg = format!("{}: feed refresh failed ({err})", podcast.title);
                    server_settings::notify_webhook(mion, &settings, "feed_error", &msg).await;
                }
            }
        }
    }

    // 2. Auto-download latest un-downloaded episodes for shows with auto_download enabled.
    let auto_dl_settings = PodcastSetting::query()
        .filter(PodcastSetting::auto_download.eq(true))
        .get()
        .await?;
    let mut auto_dl_rules: HashMap<u64, AutoDownloadRule> = HashMap::new();
    for setting in &auto_dl_settings {
        add_auto_rule(&mut auto_dl_rules, setting);
    }

    if !auto_dl_rules.is_empty() {
        let podcast_ids: Vec<u64> = auto_dl_rules.keys().copied().collect();
        let podcasts: HashMap<u64, Podcast> = Podcast::query()
            .filter(Podcast::id.is_in(podcast_ids.clone()))
            .get()
            .await?
            .into_iter()
            .map(|podcast| (podcast.id, podcast))
            .collect();
        // Load candidate episodes for every auto-download show in a single query, then keep the
        // newest `limit` per podcast in memory.
        let episodes = Episode::query()
            .filter(Episode::podcast_id.is_in(podcast_ids))
            .order_by(Episode::podcast_id.asc())
            .order_by(Episode::published_at.desc())
            .order_by(Episode::id.desc())
            .get()
            .await?;

        let mut candidates: Vec<Episode> = Vec::new();
        let mut seen_per_podcast: HashMap<u64, usize> = HashMap::new();
        for episode in episodes {
            let Some(rule) = auto_dl_rules.get(&episode.podcast_id) else {
                continue;
            };
            if let Some(duration) = episode.duration_seconds
                && (rule.min_duration.is_some_and(|min| duration < min)
                    || rule.max_duration.is_some_and(|max| duration > max))
            {
                continue;
            }
            let count = seen_per_podcast.entry(episode.podcast_id).or_insert(0);
            if *count >= rule.limit {
                continue;
            }
            *count += 1;
            candidates.push(episode);
        }

        let candidate_ids: Vec<u64> = candidates.iter().map(|e| e.id).collect();
        let existing_episode_ids: HashSet<u64> = if candidate_ids.is_empty() {
            HashSet::new()
        } else {
            EpisodeFile::query()
                .filter(EpisodeFile::episode_id.is_in(candidate_ids))
                .get()
                .await?
                .into_iter()
                .map(|f| f.episode_id)
                .collect()
        };

        for episode in candidates {
            if existing_episode_ids.contains(&episode.id) {
                continue;
            }
            let rule = auto_dl_rules.get(&episode.podcast_id);
            let title = episode.title.to_lowercase();
            let description = episode.description_plain.as_deref().unwrap_or_default().to_lowercase();
            let mut keywords: Vec<&str> = exclude_keywords.iter().map(String::as_str).collect();
            if let Some(rule) = rule {
                keywords.extend(rule.exclude_keywords.iter().map(String::as_str));
            }
            if keywords
                .iter()
                .any(|keyword| title.contains(keyword) || description.contains(keyword))
            {
                continue;
            }

            let podcast_id = episode.podcast_id;
            let ext = extension_from_media_type_or_url(episode.media_type.as_deref(), &episode.audio_url);
            let naming = download_naming::DownloadNaming::from_episode(&episode, podcasts.get(&podcast_id));
            let filename = download_naming::render_filename(&settings.download_filename_template, &naming, ext);
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos());
            let scratch_dir = tmp_dir.join(format!("auto-download-{}-{stamp}", episode.id));
            match downloader::download_audio_file(
                &episode.audio_url,
                &scratch_dir,
                &tmp_dir,
                &filename,
                mion.allow_private_urls,
            )
            .await
            {
                Ok(downloaded) => {
                    let object_key = format!("podcasts/{podcast_id}/{filename}");
                    match storage.put_file(&object_key, &downloaded.path).await {
                        Ok(size_bytes) => {
                            let size = i64::try_from(size_bytes).unwrap_or(i64::MAX);
                            let _ = create!(EpisodeFile {
                                episode_id: episode.id,
                                local_path: &object_key,
                                file_size_bytes: size,
                                mime_type: downloaded.mime_type.as_deref(),
                                etag: downloaded.etag.as_deref(),
                                downloaded_at: laravel::now(),
                            })
                            .await;
                            report.downloaded += 1;
                        }
                        Err(err) => {
                            tracing::warn!(error = %err, episode_id = episode.id, "Failed to store downloaded media");
                            report.errors += 1;
                        }
                    }
                    let _ = fs::remove_dir_all(&scratch_dir).await;
                }
                Err(err) => {
                    let _ = fs::remove_dir_all(&scratch_dir).await;
                    report.errors += 1;
                    let msg = format!("Auto-download failed for {}: {}", episode.title, err);
                    server_settings::notify_webhook(mion, &settings, "download_failed", &msg).await;
                }
            }
        }
    }

    // 3. Auto-cleanup expired / played / excess downloaded files.
    let cleanup_settings = PodcastSetting::query()
        .filter(PodcastSetting::auto_cleanup_days.is_not_null())
        .get()
        .await?;
    let now_secs = Utc::now().timestamp();

    let mut cutoff_by_podcast: HashMap<u64, i64> = HashMap::new();
    for setting in &cleanup_settings {
        if let Some(days) = setting.auto_cleanup_days.filter(|&d| d > 0) {
            let cutoff = now_secs - ChronoDuration::days(days).num_seconds();
            cutoff_by_podcast
                .entry(setting.podcast_id)
                .and_modify(|existing| *existing = (*existing).min(cutoff))
                .or_insert(cutoff);
        }
    }

    if !cutoff_by_podcast.is_empty() {
        let podcast_ids: Vec<u64> = cutoff_by_podcast.keys().copied().collect();
        let episodes = Episode::query()
            .filter(Episode::podcast_id.is_in(podcast_ids))
            .get()
            .await?;
        let cutoff_by_episode: HashMap<u64, i64> = episodes
            .into_iter()
            .filter_map(|e| cutoff_by_podcast.get(&e.podcast_id).map(|c| (e.id, *c)))
            .collect();
        if !cutoff_by_episode.is_empty() {
            let ep_ids: Vec<u64> = cutoff_by_episode.keys().copied().collect();
            let files = EpisodeFile::query()
                .filter(EpisodeFile::episode_id.is_in(ep_ids))
                .get()
                .await?;
            for file in files {
                let Some(&cutoff_secs) = cutoff_by_episode.get(&file.episode_id) else {
                    continue;
                };
                if file.created_at.as_second() > cutoff_secs {
                    continue;
                }
                let _ = storage.delete(&file.local_path).await;
                let _ = file.delete().await;
                report.cleaned_up += 1;
            }
        }
    }

    if settings.auto_cleanup_days > 0 {
        let cutoff_secs = now_secs - ChronoDuration::days(i64::from(settings.auto_cleanup_days)).num_seconds();
        let files = EpisodeFile::query().get().await?;
        for file in files {
            if file.created_at.as_second() > cutoff_secs {
                continue;
            }
            let _ = storage.delete(&file.local_path).await;
            let _ = file.delete().await;
            report.cleaned_up += 1;
        }
    }

    if settings.delete_after_played {
        let completed_ids: Vec<u64> = PlaybackPosition::query()
            .filter(PlaybackPosition::completed.eq(true))
            .get()
            .await?
            .into_iter()
            .map(|p| p.episode_id)
            .collect();
        if !completed_ids.is_empty() {
            let files = EpisodeFile::query()
                .filter(EpisodeFile::episode_id.is_in(completed_ids))
                .get()
                .await?;
            for file in files {
                let _ = storage.delete(&file.local_path).await;
                let _ = file.delete().await;
                report.cleaned_up += 1;
            }
        }
    }

    if settings.keep_latest_per_podcast > 0 {
        let keep = settings.keep_latest_per_podcast as usize;
        let all_files = EpisodeFile::query()
            .order_by(EpisodeFile::downloaded_at.desc())
            .order_by(EpisodeFile::id.desc())
            .get()
            .await?;
        let episode_ids: Vec<u64> = all_files
            .iter()
            .map(|f| f.episode_id)
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        let podcast_by_episode: HashMap<u64, u64> = if episode_ids.is_empty() {
            HashMap::new()
        } else {
            Episode::query()
                .filter(Episode::id.is_in(episode_ids))
                .get()
                .await?
                .into_iter()
                .map(|e| (e.id, e.podcast_id))
                .collect()
        };
        let mut counts_by_podcast: HashMap<u64, usize> = HashMap::new();
        for file in all_files {
            let Some(&podcast_id) = podcast_by_episode.get(&file.episode_id) else {
                continue;
            };
            let count = counts_by_podcast.entry(podcast_id).or_insert(0);
            *count += 1;
            if *count > keep {
                let _ = storage.delete(&file.local_path).await;
                let _ = file.delete().await;
                report.cleaned_up += 1;
            }
        }
    }

    match backup::run_daily_backup().await {
        Ok(Some(path)) => {
            report.backed_up = 1;
            tracing::info!(path = %path.display(), "daily database backup created");
        }
        Ok(None) => {}
        Err(err) => {
            report.errors += 1;
            tracing::warn!(error = %err, "daily database backup failed");
        }
    }

    Ok(report)
}

pub async fn run_now(Authenticated(user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    if user.role != ROLE_ADMIN {
        return Ok(ApiError::forbidden("Admin privileges are required.").into_response());
    }

    let report = run_maintenance_cycle(&mion).await?;
    Ok(Json(json!(report)).into_response())
}
