use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use chrono::{Duration as ChronoDuration, Utc};
use laravel::config::Section;
use laravel::model::{create, update};
use laravel::prelude::*;
use serde::Serialize;
use serde_json::json;
use tokio::fs;
use tokio::sync::Mutex;

use crate::config::mion::Mion;
use crate::http::handlers::podcasts::{self, RefreshResult};
use crate::http::handlers::server_settings::{self, ServerSettings};
use crate::models::{
    DownloadEvent, Episode, EpisodeFile, PlaybackPosition, Podcast, PodcastSetting, ROLE_ADMIN, Subscription, User,
};
use crate::services::episode_download;
use crate::services::{backup, sponsorblock};
use crate::support::api_error::ApiError;
use crate::support::media_storage::MediaStorage;
use crate::support::storage::{extension_from_media_type_or_url, resolve_path};

const MAX_AUTO_DOWNLOAD_PER_SHOW: u64 = 3;

/// Serializes maintenance cycles so manual runs and the background scheduler cannot overlap.
static MAINTENANCE_LOCK: LazyLock<Mutex<()>> = LazyLock::new(|| Mutex::new(()));

/// Serializes heavy maintenance work (scheduler cycles and backup restore sidecar swaps).
pub(crate) async fn lock_maintenance() -> tokio::sync::MutexGuard<'static, ()> {
    MAINTENANCE_LOCK.lock().await
}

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

struct MaintenanceContext<'a> {
    mion: &'a Mion,
    settings: ServerSettings,
    tmp_dir: PathBuf,
    storage: MediaStorage,
    now_seconds: i64,
    digest_lines: Vec<String>,
}

impl<'a> MaintenanceContext<'a> {
    async fn new(mion: &'a Mion) -> laravel::Result<Self> {
        let settings = server_settings::load_settings(mion).await;
        let base_path = laravel::config().app.base_path.clone();
        let media_dir = resolve_path(&base_path, &mion.media_dir);
        let storage = MediaStorage::from_config(mion, &base_path)?;
        Ok(Self {
            mion,
            settings,
            tmp_dir: media_dir.join(".tmp"),
            storage,
            now_seconds: laravel::now().timestamp().as_second(),
            digest_lines: Vec::new(),
        })
    }

    fn exclude_keywords(&self) -> Vec<String> {
        self.settings
            .exclude_keywords
            .split(',')
            .map(|value| value.trim().to_lowercase())
            .filter(|value| !value.is_empty())
            .collect()
    }

    async fn record_ytdlp_event(
        &self,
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
}

/// Runs a single maintenance pass: refreshes active RSS feeds, retries and refreshes YouTube
/// downloads, executes per-show auto-downloads, cleans up expired media, and runs the backup.
///
/// # Errors
///
/// Returns a database or storage initialization error that aborts the maintenance pass.
pub async fn run_maintenance_cycle(mion: &Mion) -> laravel::Result<MaintenanceReport> {
    let _guard = MAINTENANCE_LOCK.lock().await;
    let mut ctx = MaintenanceContext::new(mion).await?;
    let mut report = MaintenanceReport::default();

    refresh_active_feeds(&mut ctx, &mut report).await?;
    let failed_youtube_ids = retry_failed_ytdlp_downloads(&mut ctx, &mut report).await?;
    refresh_stale_youtube_downloads(&mut ctx, &mut report).await?;
    auto_download_episodes(&mut ctx, &mut report, &failed_youtube_ids).await?;
    send_failure_digest(&mut ctx, &mut report).await;
    cleanup_downloads(&mut ctx, &mut report).await?;
    run_daily_backup(&mut report).await;

    Ok(report)
}

async fn refresh_active_feeds(ctx: &mut MaintenanceContext<'_>, report: &mut MaintenanceReport) -> laravel::Result<()> {
    let active_podcast_ids: Vec<u64> = Subscription::query()
        .filter(Subscription::deleted_at.is_null())
        .get()
        .await?
        .into_iter()
        .map(|subscription| subscription.podcast_id)
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    if active_podcast_ids.is_empty() {
        return Ok(());
    }

    let mut podcasts = Podcast::query()
        .filter(Podcast::id.is_in(active_podcast_ids) & Podcast::is_local.eq(false))
        .get()
        .await?;

    for podcast in &mut podcasts {
        if podcast
            .next_fetch_at
            .is_some_and(|next| next.as_second() > ctx.now_seconds)
        {
            continue;
        }
        match podcasts::refresh_podcast_record(podcast, ctx.mion, false).await? {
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
                    server_settings::notify_webhook(ctx.mion, &ctx.settings, "new_episode", &msg).await;
                    crate::services::push::notify_new_episodes(ctx.mion, podcast, &added_episode_ids).await;
                }
            }
            RefreshResult::Failed(err) => {
                report.errors += 1;
                let msg = format!("{}: feed refresh failed ({err})", podcast.title);
                server_settings::notify_webhook(ctx.mion, &ctx.settings, "feed_error", &msg).await;
            }
        }
    }
    Ok(())
}

/// Retries failed yt-dlp downloads within the retry budget and returns YouTube episode IDs that
/// have failed recently so the auto-download phase does not duplicate those attempts.
async fn retry_failed_ytdlp_downloads(
    ctx: &mut MaintenanceContext<'_>,
    report: &mut MaintenanceReport,
) -> laravel::Result<HashSet<u64>> {
    let failed_events: Vec<DownloadEvent> = DownloadEvent::query()
        .filter(DownloadEvent::status.eq("failed"))
        .order_by(DownloadEvent::created_at.desc())
        .get()
        .await?;
    let retry_window_cutoff = ctx.now_seconds - 7 * 24 * 3600;
    let mut failed_by_episode: HashMap<u64, Vec<DownloadEvent>> = HashMap::new();
    for event in failed_events {
        if event.created_at.as_second() < retry_window_cutoff {
            continue;
        }
        failed_by_episode.entry(event.episode_id).or_default().push(event);
    }
    let mut failed_youtube_episode_ids = HashSet::new();
    if failed_by_episode.is_empty() {
        return Ok(failed_youtube_episode_ids);
    }

    let episode_ids: Vec<u64> = failed_by_episode.keys().copied().collect();
    let episodes_by_id: HashMap<u64, Episode> = Episode::query()
        .filter(Episode::id.is_in(episode_ids))
        .get()
        .await?
        .into_iter()
        .map(|episode| (episode.id, episode))
        .collect();
    let existing_file_ids: HashSet<u64> = EpisodeFile::query()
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
        if !episode_download::is_ytdlp_episode(episode) {
            continue;
        }
        failed_youtube_episode_ids.insert(*episode_id);
        if existing_file_ids.contains(episode_id) || !ctx.mion.ytdlp_enabled {
            continue;
        }
        let retry_failures = events.iter().filter(|event| event.client == "ytdlp-retry").count() as i64;
        if retry_failures >= ctx.mion.ytdlp_retry_max {
            continue;
        }
        let user_id = events.first().and_then(|event| event.user_id);
        retry_youtube_episode(ctx, report, episode, user_id, retry_failures).await?;
    }
    Ok(failed_youtube_episode_ids)
}

async fn retry_youtube_episode(
    ctx: &mut MaintenanceContext<'_>,
    report: &mut MaintenanceReport,
    episode: &Episode,
    user_id: Option<u64>,
    retry_failures: i64,
) -> laravel::Result<()> {
    let podcast = Podcast::find(episode.podcast_id).await?;
    let filename = episode_download::episode_filename(
        episode,
        podcast.as_ref(),
        &ctx.settings.download_filename_template,
        "mp3",
    );
    let scratch_dir = episode_download::scratch_dir(&ctx.tmp_dir, "ytdlp-retry", episode.id);
    let attempt = retry_failures + 1;
    let result =
        episode_download::download_episode_audio(ctx.mion, episode, &scratch_dir, &ctx.tmp_dir, &filename, None).await;
    match result {
        Ok(downloaded) => {
            let key = episode_download::object_key(episode, &filename);
            match ctx.storage.put_file(&key, &downloaded.path).await {
                Ok(_) => match episode_download::upsert_episode_file(episode.id, &key, &downloaded).await {
                    Ok(record) => {
                        report.retried_downloads += 1;
                        ctx.record_ytdlp_event(
                            episode,
                            user_id,
                            "ytdlp-retry",
                            "completed",
                            record.file_size_bytes,
                            None,
                        )
                        .await;
                    }
                    Err(err) => {
                        report.errors += 1;
                        let reason = err.to_string();
                        ctx.record_ytdlp_event(episode, user_id, "ytdlp-retry", "failed", 0, Some(&reason))
                            .await;
                        ctx.digest_lines.push(format!(
                            "{}: storage failed after retry {attempt}/{} ({reason})",
                            episode.title, ctx.mion.ytdlp_retry_max
                        ));
                    }
                },
                Err(err) => {
                    report.errors += 1;
                    let reason = err.to_string();
                    ctx.record_ytdlp_event(episode, user_id, "ytdlp-retry", "failed", 0, Some(&reason))
                        .await;
                    ctx.digest_lines.push(format!(
                        "{}: storage failed after retry {attempt}/{} ({reason})",
                        episode.title, ctx.mion.ytdlp_retry_max
                    ));
                }
            }
        }
        Err(err) => {
            report.errors += 1;
            let reason = err.to_string();
            ctx.record_ytdlp_event(episode, user_id, "ytdlp-retry", "failed", 0, Some(&reason))
                .await;
            let suffix = if attempt >= ctx.mion.ytdlp_retry_max {
                format!("retry {attempt}/{}, giving up", ctx.mion.ytdlp_retry_max)
            } else {
                format!("retry {attempt}/{}", ctx.mion.ytdlp_retry_max)
            };
            ctx.digest_lines.push(format!("{}: {reason} ({suffix})", episode.title));
        }
    }
    let _ = fs::remove_dir_all(&scratch_dir).await;
    Ok(())
}

async fn refresh_stale_youtube_downloads(
    ctx: &mut MaintenanceContext<'_>,
    report: &mut MaintenanceReport,
) -> laravel::Result<()> {
    if !ctx.mion.ytdlp_enabled || ctx.mion.ytdlp_redownload_days <= 0 {
        return Ok(());
    }
    let cutoff = ctx.now_seconds - ctx.mion.ytdlp_redownload_days * 24 * 3600;
    let stale_files: Vec<EpisodeFile> = EpisodeFile::query()
        .order_by(EpisodeFile::downloaded_at.asc())
        .get()
        .await?
        .into_iter()
        .filter(|file| file.downloaded_at.as_second() <= cutoff)
        .collect();
    if stale_files.is_empty() {
        return Ok(());
    }

    let episode_ids: Vec<u64> = stale_files.iter().map(|file| file.episode_id).collect();
    let episodes: HashMap<u64, Episode> = Episode::query()
        .filter(Episode::id.is_in(episode_ids))
        .get()
        .await?
        .into_iter()
        .map(|episode| (episode.id, episode))
        .collect();
    for file in stale_files {
        let Some(episode) = episodes.get(&file.episode_id) else {
            continue;
        };
        if !episode_download::is_ytdlp_episode(episode) {
            continue;
        }
        refresh_stale_youtube_file(ctx, report, episode, &file).await?;
        report.sponsorblock_updated += sponsorblock::refresh_episode_segments(ctx.mion, episode).await;
    }
    Ok(())
}

async fn refresh_stale_youtube_file(
    ctx: &mut MaintenanceContext<'_>,
    report: &mut MaintenanceReport,
    episode: &Episode,
    file: &EpisodeFile,
) -> laravel::Result<()> {
    let filename = if let Some(name) = Path::new(&file.local_path).file_name().and_then(|name| name.to_str()) {
        name.to_string()
    } else {
        let podcast = Podcast::find(episode.podcast_id).await?;
        episode_download::episode_filename(
            episode,
            podcast.as_ref(),
            &ctx.settings.download_filename_template,
            "mp3",
        )
    };
    let scratch_dir = episode_download::scratch_dir(&ctx.tmp_dir, "ytdlp-refresh", episode.id);
    let result =
        episode_download::download_episode_audio(ctx.mion, episode, &scratch_dir, &ctx.tmp_dir, &filename, None).await;
    match result {
        Ok(downloaded) => match ctx.storage.put_file(&file.local_path, &downloaded.path).await {
            Ok(_) => match episode_download::upsert_episode_file(episode.id, &file.local_path, &downloaded).await {
                Ok(_) => report.redownloaded += 1,
                Err(err) => {
                    report.errors += 1;
                    tracing::warn!(error = %err, episode_id = episode.id, "Failed to update refreshed media file");
                }
            },
            Err(err) => {
                let reason = err.to_string();
                mark_redownload_failed(ctx, report, episode, &reason).await;
            }
        },
        Err(err) => {
            let reason = err.to_string();
            mark_redownload_failed(ctx, report, episode, &reason).await;
        }
    }
    let _ = fs::remove_dir_all(&scratch_dir).await;
    Ok(())
}

async fn mark_redownload_failed(
    ctx: &mut MaintenanceContext<'_>,
    report: &mut MaintenanceReport,
    episode: &Episode,
    reason: &str,
) {
    report.errors += 1;
    if let Some(mut file) = EpisodeFile::first_where(EpisodeFile::episode_id.eq(episode.id))
        .await
        .ok()
        .flatten()
    {
        let _ = update!(file {
            downloaded_at: laravel::now()
        })
        .await;
    }
    ctx.record_ytdlp_event(episode, None, "ytdlp-redownload", "failed", 0, Some(reason))
        .await;
    ctx.digest_lines
        .push(format!("{}: auto refresh failed ({reason})", episode.title));
}

async fn auto_download_episodes(
    ctx: &mut MaintenanceContext<'_>,
    report: &mut MaintenanceReport,
    failed_youtube_ids: &HashSet<u64>,
) -> laravel::Result<()> {
    let auto_dl_settings = PodcastSetting::query()
        .filter(PodcastSetting::auto_download.eq(true))
        .get()
        .await?;
    let mut auto_dl_rules: HashMap<u64, AutoDownloadRule> = HashMap::new();
    for setting in &auto_dl_settings {
        add_auto_rule(&mut auto_dl_rules, setting);
    }
    if auto_dl_rules.is_empty() {
        return Ok(());
    }

    let podcast_ids: Vec<u64> = auto_dl_rules.keys().copied().collect();
    let podcasts: HashMap<u64, Podcast> = Podcast::query()
        .filter(Podcast::id.is_in(podcast_ids.clone()))
        .get()
        .await?
        .into_iter()
        .map(|podcast| (podcast.id, podcast))
        .collect();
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

    let candidate_ids: Vec<u64> = candidates.iter().map(|episode| episode.id).collect();
    let existing_episode_ids: HashSet<u64> = if candidate_ids.is_empty() {
        HashSet::new()
    } else {
        EpisodeFile::query()
            .filter(EpisodeFile::episode_id.is_in(candidate_ids))
            .get()
            .await?
            .into_iter()
            .map(|file| file.episode_id)
            .collect()
    };
    let exclude_keywords = ctx.exclude_keywords();

    for episode in candidates {
        if existing_episode_ids.contains(&episode.id) {
            continue;
        }
        let is_youtube = episode_download::is_ytdlp_episode(&episode);
        if is_youtube && failed_youtube_ids.contains(&episode.id) {
            continue;
        }
        if is_youtube && !ctx.mion.ytdlp_enabled {
            continue;
        }
        let rule = auto_dl_rules.get(&episode.podcast_id);
        if !auto_download_keywords_allow(&episode, rule, &exclude_keywords) {
            continue;
        }
        auto_download_episode(ctx, report, &episode, podcasts.get(&episode.podcast_id)).await;
    }
    Ok(())
}

fn auto_download_keywords_allow(
    episode: &Episode,
    rule: Option<&AutoDownloadRule>,
    exclude_keywords: &[String],
) -> bool {
    let title = episode.title.to_lowercase();
    let description = episode.description_plain.as_deref().unwrap_or_default().to_lowercase();
    let mut keywords: Vec<&str> = exclude_keywords.iter().map(String::as_str).collect();
    if let Some(rule) = rule {
        keywords.extend(rule.exclude_keywords.iter().map(String::as_str));
    }
    !keywords
        .iter()
        .any(|keyword| title.contains(keyword) || description.contains(keyword))
}

async fn auto_download_episode(
    ctx: &mut MaintenanceContext<'_>,
    report: &mut MaintenanceReport,
    episode: &Episode,
    podcast: Option<&Podcast>,
) {
    let ext = extension_from_media_type_or_url(episode.media_type.as_deref(), &episode.audio_url);
    let filename = episode_download::episode_filename(episode, podcast, &ctx.settings.download_filename_template, ext);
    let scratch_dir = episode_download::scratch_dir(&ctx.tmp_dir, "auto-download", episode.id);
    let is_youtube = episode_download::is_ytdlp_episode(episode);
    let result =
        episode_download::download_episode_audio(ctx.mion, episode, &scratch_dir, &ctx.tmp_dir, &filename, None).await;
    match result {
        Ok(downloaded) => {
            let key = episode_download::object_key(episode, &filename);
            match ctx.storage.put_file(&key, &downloaded.path).await {
                Ok(_) => match episode_download::upsert_episode_file(episode.id, &key, &downloaded).await {
                    Ok(_) => report.downloaded += 1,
                    Err(err) => {
                        tracing::warn!(error = %err, episode_id = episode.id, "Failed to store downloaded media");
                        report.errors += 1;
                    }
                },
                Err(err) => {
                    tracing::warn!(error = %err, episode_id = episode.id, "Failed to store downloaded media");
                    report.errors += 1;
                }
            }
        }
        Err(err) => {
            report.errors += 1;
            let reason = err.to_string();
            if is_youtube {
                ctx.record_ytdlp_event(episode, None, "auto-download", "failed", 0, Some(&reason))
                    .await;
                ctx.digest_lines
                    .push(format!("{}: {reason} (auto-download)", episode.title));
            } else {
                let msg = format!("Auto-download failed for {}: {reason}", episode.title);
                server_settings::notify_webhook(ctx.mion, &ctx.settings, "download_failed", &msg).await;
            }
        }
    }
    let _ = fs::remove_dir_all(&scratch_dir).await;
}

async fn send_failure_digest(ctx: &mut MaintenanceContext<'_>, report: &mut MaintenanceReport) {
    if ctx.digest_lines.is_empty() {
        return;
    }
    let msg = format!(
        "yt-dlp download failure digest ({}):\n{}",
        ctx.digest_lines.len(),
        ctx.digest_lines.join("\n")
    );
    server_settings::notify_webhook(ctx.mion, &ctx.settings, "download_failed", &msg).await;
    report.digest_notifications = 1;
}

async fn cleanup_downloads(ctx: &mut MaintenanceContext<'_>, report: &mut MaintenanceReport) -> laravel::Result<()> {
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
            .filter_map(|episode| {
                cutoff_by_podcast
                    .get(&episode.podcast_id)
                    .map(|cutoff| (episode.id, *cutoff))
            })
            .collect();
        if !cutoff_by_episode.is_empty() {
            let episode_ids: Vec<u64> = cutoff_by_episode.keys().copied().collect();
            let files = EpisodeFile::query()
                .filter(EpisodeFile::episode_id.is_in(episode_ids))
                .get()
                .await?;
            for file in files {
                let Some(&cutoff_secs) = cutoff_by_episode.get(&file.episode_id) else {
                    continue;
                };
                if file.created_at.as_second() <= cutoff_secs {
                    delete_file_record(ctx, file).await;
                    report.cleaned_up += 1;
                }
            }
        }
    }

    if ctx.settings.auto_cleanup_days > 0 {
        let cutoff_secs = now_secs - ChronoDuration::days(i64::from(ctx.settings.auto_cleanup_days)).num_seconds();
        for file in EpisodeFile::query().get().await? {
            if file.created_at.as_second() <= cutoff_secs {
                delete_file_record(ctx, file).await;
                report.cleaned_up += 1;
            }
        }
    }

    if ctx.settings.delete_after_played {
        let completed_ids: Vec<u64> = PlaybackPosition::query()
            .filter(PlaybackPosition::completed.eq(true))
            .get()
            .await?
            .into_iter()
            .map(|position| position.episode_id)
            .collect();
        if !completed_ids.is_empty() {
            let files = EpisodeFile::query()
                .filter(EpisodeFile::episode_id.is_in(completed_ids))
                .get()
                .await?;
            for file in files {
                delete_file_record(ctx, file).await;
                report.cleaned_up += 1;
            }
        }
    }

    if ctx.settings.keep_latest_per_podcast > 0 {
        cleanup_excess_downloads(ctx, report, ctx.settings.keep_latest_per_podcast as usize).await?;
    }
    Ok(())
}

async fn cleanup_excess_downloads(
    ctx: &MaintenanceContext<'_>,
    report: &mut MaintenanceReport,
    keep: usize,
) -> laravel::Result<()> {
    let all_files = EpisodeFile::query()
        .order_by(EpisodeFile::downloaded_at.desc())
        .order_by(EpisodeFile::id.desc())
        .get()
        .await?;
    let episode_ids: Vec<u64> = all_files
        .iter()
        .map(|file| file.episode_id)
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
            .map(|episode| (episode.id, episode.podcast_id))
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
            delete_file_record(ctx, file).await;
            report.cleaned_up += 1;
        }
    }
    Ok(())
}

async fn delete_file_record(ctx: &MaintenanceContext<'_>, file: EpisodeFile) {
    let _ = ctx.storage.delete(&file.local_path).await;
    let _ = file.delete().await;
}

async fn run_daily_backup(report: &mut MaintenanceReport) {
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
}

pub async fn run_now(Authenticated(user): Authenticated<User>, mion: Section<Mion>) -> laravel::Result<Response> {
    if user.role != ROLE_ADMIN {
        return Ok(ApiError::forbidden("Admin privileges are required.").into_response());
    }

    let report = run_maintenance_cycle(&mion).await?;
    Ok(Json(json!(report)).into_response())
}
