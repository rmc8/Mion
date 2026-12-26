use laravel::config::Section;
use laravel::console::{Console, command};

use crate::config::mion::Mion;
use crate::services::scheduler;

/// Refresh active RSS feeds, auto-download new episodes, and clean up expired files.
#[command("mion:maintenance")]
async fn maintenance(console: &mut Console, mion: Section<Mion>) -> laravel::Result<()> {
    let report = scheduler::run_maintenance_cycle(&mion).await?;
    console.line(format!(
        "Maintenance finished: refreshed={} added_episodes={} queued={} downloaded={} cleaned_up={} backed_up={} redownloaded={} sponsorblock_updated={} retried_downloads={} digest_notifications={} errors={}",
        report.refreshed, report.added_episodes, report.queued, report.downloaded, report.cleaned_up, report.backed_up, report.redownloaded, report.sponsorblock_updated, report.retried_downloads, report.digest_notifications, report.errors
    ));
    Ok(())
}
