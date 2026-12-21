use std::collections::HashSet;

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
use crate::services::downloader;
use crate::support::api_error::ApiError;
use crate::support::storage::{extension_from_media_type_or_url, resolve_path, sanitize_filename_component};

const MAX_AUTO_DOWNLOAD_PER_SHOW: u64 = 3;

#[derive(Debug, Default, Serialize)]
pub struct MaintenanceReport {
    pub refreshed: usize,
    pub added_episodes: usize,
    pub downloaded: usize,
    pub cleaned_up: usize,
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
            .filter(Podcast::id.is_in(active_podcast_ids))
            .get()
            .await?;

        for podcast in &mut podcasts {
            match podcasts::refresh_podcast_record(podcast, mion.allow_private_urls).await? {
                RefreshResult::NotModified => {
                    report.refreshed += 1;
                }
                RefreshResult::Updated { added_episodes } => {
                    report.refreshed += 1;
                    report.added_episodes += added_episodes;
                    if added_episodes > 0 {
                        let msg = format!("{}: +{added_episodes} new episode(s)", podcast.title);
                        server_settings::notify_webhook(mion, &settings, "new_episode", &msg).await;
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
    let auto_dl_podcast_ids: Vec<u64> = auto_dl_settings
        .iter()
        .map(|s| s.podcast_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();

    for podcast_id in auto_dl_podcast_ids {
        let keep_limit = auto_dl_settings
            .iter()
            .filter(|s| s.podcast_id == podcast_id)
            .filter_map(|s| s.keep_latest)
            .filter(|&v| v > 0)
            .max()
            .and_then(|v| u64::try_from(v).ok())
            .unwrap_or(MAX_AUTO_DOWNLOAD_PER_SHOW)
            .min(MAX_AUTO_DOWNLOAD_PER_SHOW);

        let latest = Episode::query()
            .filter(Episode::podcast_id.eq(podcast_id))
            .order_by(Episode::published_at.desc())
            .order_by(Episode::id.desc())
            .limit(keep_limit)
            .get()
            .await?;

        let show_dir = media_dir.join(podcast_id.to_string());
        for episode in latest {
            let exists = EpisodeFile::first_where(EpisodeFile::episode_id.eq(episode.id))
                .await?
                .is_some();
            if exists {
                continue;
            }
            if !exclude_keywords.is_empty() {
                let lower_title = episode.title.to_lowercase();
                if exclude_keywords.iter().any(|kw| lower_title.contains(kw)) {
                    continue;
                }
            }

            let ext = extension_from_media_type_or_url(episode.media_type.as_deref(), &episode.audio_url);
            let filename = format!("{}.{ext}", sanitize_filename_component(&episode.id.to_string()));
            match downloader::download_audio_file(
                &episode.audio_url,
                &show_dir,
                &tmp_dir,
                &filename,
                mion.allow_private_urls,
            )
            .await
            {
                Ok(downloaded) => {
                    let local_path = format!("{podcast_id}/{filename}");
                    let size = i64::try_from(downloaded.file_size_bytes).unwrap_or(i64::MAX);
                    let _ = create!(EpisodeFile {
                        episode_id: episode.id,
                        local_path: &local_path,
                        file_size_bytes: size,
                        mime_type: downloaded.mime_type.as_deref(),
                        etag: downloaded.etag.as_deref(),
                        downloaded_at: laravel::now(),
                    })
                    .await;
                    report.downloaded += 1;
                }
                Err(_) => {
                    report.errors += 1;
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

    for setting in cleanup_settings {
        let Some(days) = setting.auto_cleanup_days.filter(|&d| d > 0) else {
            continue;
        };
        let cutoff_secs = now_secs - ChronoDuration::days(days).num_seconds();

        let episodes = Episode::query()
            .filter(Episode::podcast_id.eq(setting.podcast_id))
            .get()
            .await?;
        let ep_ids: Vec<u64> = episodes.into_iter().map(|e| e.id).collect();
        if ep_ids.is_empty() {
            continue;
        }

        let files = EpisodeFile::query()
            .filter(EpisodeFile::episode_id.is_in(ep_ids))
            .get()
            .await?;

        for file in files {
            if file.created_at.as_second() > cutoff_secs {
                continue;
            }
            let abs_path = media_dir.join(&file.local_path);
            let _ = fs::remove_file(&abs_path).await;
            let _ = file.delete().await;
            report.cleaned_up += 1;
        }
    }

    if settings.auto_cleanup_days > 0 {
        let cutoff_secs = now_secs - ChronoDuration::days(i64::from(settings.auto_cleanup_days)).num_seconds();
        let files = EpisodeFile::query().get().await?;
        for file in files {
            if file.created_at.as_second() > cutoff_secs {
                continue;
            }
            let abs_path = media_dir.join(&file.local_path);
            let _ = fs::remove_file(&abs_path).await;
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
                let abs_path = media_dir.join(&file.local_path);
                let _ = fs::remove_file(&abs_path).await;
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
        let mut counts_by_podcast: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
        for file in all_files {
            let Some(ep) = Episode::find(file.episode_id).await? else {
                continue;
            };
            let count = counts_by_podcast.entry(ep.podcast_id).or_insert(0);
            *count += 1;
            if *count > keep {
                let abs_path = media_dir.join(&file.local_path);
                let _ = fs::remove_file(&abs_path).await;
                let _ = file.delete().await;
                report.cleaned_up += 1;
            }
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
