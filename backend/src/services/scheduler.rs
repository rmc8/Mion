use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use chrono::{Duration as ChronoDuration, Utc};
use laravel::config::Section;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;
use tokio::fs;

use crate::config::mion::Mion;
use crate::http::handlers::podcasts::{self, RefreshResult};
use crate::http::handlers::server_settings;
use crate::models::{
    DownloadEvent, Episode, EpisodeFile, EpisodeSkipSegment, PlaybackPosition, Podcast, PodcastSetting, ROLE_ADMIN,
    Subscription, User,
};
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
    pub redownloaded: usize,
    pub sponsorblock_updated: usize,
    pub retried_downloads: usize,
    pub digest_notifications: usize,
    pub errors: usize,
}

fn is_youtube_episode(episode: &Episode) -> bool {
    episode
        .media_type
        .as_deref()
        .is_some_and(|mime| mime.eq_ignore_ascii_case("video/youtube"))
}

async fn record_ytdlp_event(
    episode: &Episode,
    user_id: Option<u64>,
    client: &str,
    status: &str,
    bytes: i64,
    error_message: Option<&str>,
) {
    if let Err(err) = create!(DownloadEvent {
        episode_id: episode.id,
        podcast_id: episode.podcast_id,
        user_id,
        client,
        feed_key: None::<&str>,
        status,
        bytes,
        error_message,
    })
    .await
    {
        tracing::warn!(error = %err, episode_id = episode.id, "Failed to record yt-dlp download event");
    }
}

async fn refresh_sponsorblock_segments(mion: &Mion, episode: &Episode) -> usize {
    if !mion.sponsorblock_enabled {
        return 0;
    }
    let Some(video_id) = crate::services::sponsorblock::video_id_for_episode(episode) else {
        return 0;
    };
    let segments = match crate::services::sponsorblock::fetch_segments(mion, &video_id).await {
        Ok(segments) => segments,
        Err(err) => {
            tracing::warn!(error = %err, episode_id = episode.id, "SponsorBlock refresh failed");
            return 0;
        }
    };
    let existing = EpisodeSkipSegment::query()
        .filter(EpisodeSkipSegment::episode_id.eq(episode.id) & EpisodeSkipSegment::source.eq("sponsorblock"))
        .get()
        .await
        .unwrap_or_default();
    for row in existing {
        let _ = row.delete().await;
    }
    let mut inserted = 0usize;
    for segment in segments {
        let start = segment["start_time"].as_f64().unwrap_or_default();
        let end = segment["end_time"].as_f64().unwrap_or_default();
        if !start.is_finite() || !end.is_finite() || end <= start || start < 0.0 {
            continue;
        }
        let category = segment["category"].as_str().unwrap_or("sponsor");
        let raw_title = segment["title"].as_str().unwrap_or_default().trim();
        let title = if raw_title.is_empty() {
            category.to_string()
        } else {
            raw_title.chars().take(160).collect()
        };
        if create!(EpisodeSkipSegment {
            episode_id: episode.id,
            start_time: start,
            end_time: end,
            category: "ad",
            title: &title,
            source: "sponsorblock",
            confidence: Some(0.8),
        })
        .await
        .is_ok()
        {
            inserted += 1;
        }
    }
    inserted
}

/// Runs a single maintenance pass: refreshes active RSS feeds, executes per-show
/// auto-downloads, and cleans up expired downloaded media files.
pub async fn run_maintenance_cycle(mion: &Mion) -> laravel::Result<MaintenanceReport> {
    let mut report = MaintenanceReport::default();
    let settings = server_settings::load_settings(mion).await;
    let now_seconds = laravel::now().timestamp().as_second();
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

    // 1b. Retry failed YouTube/yt-dlp downloads and send one digest per cycle.
    let mut digest_lines: Vec<String> = Vec::new();
    let failed_events: Vec<DownloadEvent> = DownloadEvent::query()
        .filter(DownloadEvent::status.eq("failed"))
        .order_by(DownloadEvent::created_at.desc())
        .get()
        .await?;
    let retry_window_cutoff = now_seconds - 7 * 24 * 3600;
    let mut failed_by_episode: HashMap<u64, Vec<DownloadEvent>> = HashMap::new();
    for event in failed_events {
        if event.created_at.as_second() < retry_window_cutoff {
            continue;
        }
        failed_by_episode.entry(event.episode_id).or_default().push(event);
    }
    let mut failed_youtube_episode_ids: HashSet<u64> = HashSet::new();
    if !failed_by_episode.is_empty() {
        let episode_ids: Vec<u64> = failed_by_episode.keys().copied().collect();
        let episodes = Episode::query().filter(Episode::id.is_in(episode_ids)).get().await?;
        let episodes_by_id: HashMap<u64, Episode> = episodes.into_iter().map(|episode| (episode.id, episode)).collect();
        let files: HashSet<u64> = EpisodeFile::query()
            .filter(EpisodeFile::episode_id.is_in(failed_by_episode.keys().copied().collect::<Vec<_>>()))
            .get()
            .await?
            .into_iter()
            .map(|file| file.episode_id)
            .collect();
        for (episode_id, events) in &failed_by_episode {
            let Some(episode) = episodes_by_id.get(episode_id) else {
                continue;
            };
            if !is_youtube_episode(episode) {
                continue;
            }
            failed_youtube_episode_ids.insert(*episode_id);
            if files.contains(episode_id) {
                continue;
            }
            let retry_failures = events.iter().filter(|event| event.client == "ytdlp-retry").count() as i64;
            if retry_failures >= mion.ytdlp_retry_max {
                continue;
            }
            if !mion.ytdlp_enabled {
                continue;
            }
            let user_id = events.first().and_then(|event| event.user_id);
            let podcast = Podcast::find(episode.podcast_id).await?;
            let naming = download_naming::DownloadNaming::from_episode(episode, podcast.as_ref());
            let filename = download_naming::render_filename(&settings.download_filename_template, &naming, "mp3");
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |duration| duration.as_nanos());
            let scratch_dir = tmp_dir.join(format!("ytdlp-retry-{}-{stamp}", episode.id));
            let attempt = retry_failures + 1;
            match downloader::download_youtube_audio(
                &episode.audio_url,
                &scratch_dir,
                &tmp_dir,
                &filename,
                downloader::YtDlpOptions {
                    binary: &mion.ytdlp_binary,
                    cookies_file: &mion.ytdlp_cookies_file,
                    audio_quality: &mion.ytdlp_audio_quality,
                    extra_args: &mion.ytdlp_extra_args,
                    allow_private: mion.allow_private_urls,
                },
            )
            .await
            {
                Ok(downloaded) => {
                    let object_key = format!("podcasts/{}/{}", episode.podcast_id, filename);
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
                            report.retried_downloads += 1;
                            record_ytdlp_event(episode, user_id, "ytdlp-retry", "completed", size, None).await;
                        }
                        Err(err) => {
                            report.errors += 1;
                            let reason = err.to_string();
                            record_ytdlp_event(episode, user_id, "ytdlp-retry", "failed", 0, Some(&reason)).await;
                            digest_lines.push(format!(
                                "{}: storage failed after retry {attempt}/{} ({reason})",
                                episode.title, mion.ytdlp_retry_max
                            ));
                        }
                    }
                    let _ = fs::remove_dir_all(&scratch_dir).await;
                }
                Err(err) => {
                    report.errors += 1;
                    let reason = err.to_string();
                    record_ytdlp_event(episode, user_id, "ytdlp-retry", "failed", 0, Some(&reason)).await;
                    let suffix = if attempt >= mion.ytdlp_retry_max {
                        format!("retry {attempt}/{}, giving up", mion.ytdlp_retry_max)
                    } else {
                        format!("retry {attempt}/{}", mion.ytdlp_retry_max)
                    };
                    digest_lines.push(format!("{}: {reason} ({suffix})", episode.title));
                    let _ = fs::remove_dir_all(&scratch_dir).await;
                }
            }
        }
    }

    // 1c. Re-download stale YouTube downloads to refresh quality and SponsorBlock segments.
    if mion.ytdlp_enabled && mion.ytdlp_redownload_days > 0 {
        let cutoff = now_seconds - mion.ytdlp_redownload_days * 24 * 3600;
        let all_files = EpisodeFile::query()
            .order_by(EpisodeFile::downloaded_at.asc())
            .get()
            .await?;
        let stale_files: Vec<EpisodeFile> = all_files
            .into_iter()
            .filter(|file| file.downloaded_at.as_second() <= cutoff)
            .collect();
        if !stale_files.is_empty() {
            let episode_ids: Vec<u64> = stale_files.iter().map(|file| file.episode_id).collect();
            let episodes: HashMap<u64, Episode> = Episode::query()
                .filter(Episode::id.is_in(episode_ids))
                .get()
                .await?
                .into_iter()
                .map(|episode| (episode.id, episode))
                .collect();
            for mut file in stale_files {
                let Some(episode) = episodes.get(&file.episode_id) else {
                    continue;
                };
                if !is_youtube_episode(episode) {
                    continue;
                }
                let filename =
                    if let Some(name) = Path::new(&file.local_path).file_name().and_then(|name| name.to_str()) {
                        name.to_string()
                    } else {
                        let podcast = Podcast::find(episode.podcast_id).await?;
                        let naming = download_naming::DownloadNaming::from_episode(episode, podcast.as_ref());
                        download_naming::render_filename(&settings.download_filename_template, &naming, "mp3")
                    };
                let stamp = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |duration| duration.as_nanos());
                let scratch_dir = tmp_dir.join(format!("ytdlp-refresh-{}-{stamp}", episode.id));
                match downloader::download_youtube_audio(
                    &episode.audio_url,
                    &scratch_dir,
                    &tmp_dir,
                    &filename,
                    downloader::YtDlpOptions {
                        binary: &mion.ytdlp_binary,
                        cookies_file: &mion.ytdlp_cookies_file,
                        audio_quality: &mion.ytdlp_audio_quality,
                        extra_args: &mion.ytdlp_extra_args,
                        allow_private: mion.allow_private_urls,
                    },
                )
                .await
                {
                    Ok(downloaded) => match storage.put_file(&file.local_path, &downloaded.path).await {
                        Ok(size_bytes) => {
                            let size = i64::try_from(size_bytes).unwrap_or(i64::MAX);
                            match update!(file {
                                file_size_bytes: size,
                                mime_type: downloaded.mime_type.as_deref(),
                                etag: downloaded.etag.as_deref(),
                                downloaded_at: laravel::now(),
                            })
                            .await
                            {
                                Ok(()) => {
                                    report.redownloaded += 1;
                                }
                                Err(err) => {
                                    report.errors += 1;
                                    tracing::warn!(error = %err, episode_id = episode.id, "Failed to update refreshed media file");
                                }
                            }
                        }
                        Err(err) => {
                            report.errors += 1;
                            let reason = err.to_string();
                            let _ = update!(file {
                                downloaded_at: laravel::now()
                            })
                            .await;
                            record_ytdlp_event(episode, None, "ytdlp-redownload", "failed", 0, Some(&reason)).await;
                            digest_lines.push(format!("{}: auto refresh failed ({reason})", episode.title));
                        }
                    },
                    Err(err) => {
                        report.errors += 1;
                        let reason = err.to_string();
                        let _ = update!(file {
                            downloaded_at: laravel::now()
                        })
                        .await;
                        record_ytdlp_event(episode, None, "ytdlp-redownload", "failed", 0, Some(&reason)).await;
                        digest_lines.push(format!("{}: auto refresh failed ({reason})", episode.title));
                    }
                }
                let _ = fs::remove_dir_all(&scratch_dir).await;
                report.sponsorblock_updated += refresh_sponsorblock_segments(mion, episode).await;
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
            if is_youtube_episode(&episode) && failed_youtube_episode_ids.contains(&episode.id) {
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
            let is_youtube = is_youtube_episode(&episode);
            if is_youtube && !mion.ytdlp_enabled {
                continue;
            }
            let download_result = if is_youtube {
                downloader::download_youtube_audio(
                    &episode.audio_url,
                    &scratch_dir,
                    &tmp_dir,
                    &filename,
                    downloader::YtDlpOptions {
                        binary: &mion.ytdlp_binary,
                        cookies_file: &mion.ytdlp_cookies_file,
                        audio_quality: &mion.ytdlp_audio_quality,
                        extra_args: &mion.ytdlp_extra_args,
                        allow_private: mion.allow_private_urls,
                    },
                )
                .await
            } else {
                downloader::download_audio_file(
                    &episode.audio_url,
                    &scratch_dir,
                    &tmp_dir,
                    &filename,
                    mion.allow_private_urls,
                )
                .await
            };
            match download_result {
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
                    if is_youtube {
                        record_ytdlp_event(&episode, None, "auto-download", "failed", 0, Some(&err.to_string())).await;
                        digest_lines.push(format!("{}: {err} (auto-download)", episode.title));
                    } else {
                        let msg = format!("Auto-download failed for {}: {}", episode.title, err);
                        server_settings::notify_webhook(mion, &settings, "download_failed", &msg).await;
                    }
                }
            }
        }
    }

    // 2b. Send a single digest webhook for YouTube/yt-dlp failures in this cycle.
    if !digest_lines.is_empty() {
        let msg = format!(
            "yt-dlp download failure digest ({}):\n{}",
            digest_lines.len(),
            digest_lines.join("\n")
        );
        server_settings::notify_webhook(mion, &settings, "download_failed", &msg).await;
        report.digest_notifications = 1;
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
