use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Serialize;

const MAX_JOBS: usize = 50;

#[derive(Debug, Clone, Serialize)]
pub struct DownloadJob {
    pub id: u64,
    pub user_id: u64,
    pub episode_id: u64,
    pub title: String,
    pub status: String,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub error: Option<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

static JOBS: OnceLock<Mutex<Vec<DownloadJob>>> = OnceLock::new();
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

fn now_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| i64::try_from(duration.as_secs()).unwrap_or(i64::MAX))
}

fn jobs() -> &'static Mutex<Vec<DownloadJob>> {
    JOBS.get_or_init(|| Mutex::new(Vec::new()))
}

pub fn start_job(user_id: u64, episode_id: u64, title: String, total_bytes: u64) -> u64 {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let now = now_seconds();
    let job = DownloadJob {
        id,
        user_id,
        episode_id,
        title,
        status: "running".to_string(),
        received_bytes: 0,
        total_bytes,
        error: None,
        created_at: now,
        updated_at: now,
    };
    if let Ok(mut list) = jobs().lock() {
        list.push(job);
        if list.len() > MAX_JOBS
            && let Some(index) = list.iter().position(|item| item.status != "running")
        {
            list.remove(index);
        }
    }
    id
}

pub fn update_progress(id: u64, received_bytes: u64, total_bytes: Option<u64>) {
    if let Ok(mut list) = jobs().lock()
        && let Some(job) = list.iter_mut().find(|job| job.id == id)
    {
        job.received_bytes = received_bytes;
        if let Some(total) = total_bytes.filter(|value| *value > 0) {
            job.total_bytes = total;
        }
        job.updated_at = now_seconds();
    }
}

pub fn finish_job(id: u64, status: &str, error: Option<String>) {
    if let Ok(mut list) = jobs().lock()
        && let Some(job) = list.iter_mut().find(|job| job.id == id)
    {
        job.status = status.to_string();
        job.error = error;
        job.updated_at = now_seconds();
    }
}

/// Requests cancellation of a running job. The download handler discards output if it finishes
/// after cancellation was requested.
#[must_use]
pub fn cancel_job(user_id: u64, id: u64) -> bool {
    let Ok(mut list) = jobs().lock() else {
        return false;
    };
    let Some(job) = list
        .iter_mut()
        .find(|job| job.id == id && job.user_id == user_id && job.status == "running")
    else {
        return false;
    };
    job.status = "cancelled".to_string();
    job.error = Some("Cancelled".to_string());
    job.updated_at = now_seconds();
    true
}

#[must_use]
pub fn is_cancelled(id: u64) -> bool {
    let Ok(list) = jobs().lock() else {
        return false;
    };
    list.iter().any(|job| job.id == id && job.status == "cancelled")
}

/// Removes finished jobs for a user and returns the number removed.
#[must_use]
pub fn clear_finished(user_id: u64) -> usize {
    let Ok(mut list) = jobs().lock() else {
        return 0;
    };
    let before = list.len();
    list.retain(|job| job.user_id != user_id || job.status == "running");
    before.saturating_sub(list.len())
}

#[must_use]
pub fn list_for_user(user_id: u64) -> Vec<DownloadJob> {
    let Ok(list) = jobs().lock() else {
        return Vec::new();
    };
    let mut items: Vec<DownloadJob> = list.iter().filter(|job| job.user_id == user_id).cloned().collect();
    items.sort_by_key(|left| std::cmp::Reverse(left.id));
    items.truncate(30);
    items
}
