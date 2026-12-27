use std::collections::{HashMap, VecDeque};
use std::sync::LazyLock;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use laravel::event::Event;
use serde::Serialize;
use tokio::sync::broadcast;

const SYNC_HISTORY_LIMIT: usize = 256;

#[derive(Event)]
pub struct ExampleEvent {
    pub id: u64,
}

tokio::task_local! {
    /// Device/client that issued the HTTP request currently being handled, if it identified itself.
    pub(crate) static SYNC_ORIGIN: Option<String>;
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncEvent {
    pub id: u64,
    pub user_id: u64,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
}

/// Result of looking up buffered events for a reconnecting client.
pub struct SyncReplay {
    pub events: Vec<SyncEvent>,
    /// True when events newer than `after_id` were evicted from the buffer.
    pub gap: bool,
}

struct SyncHistory {
    events: HashMap<u64, VecDeque<SyncEvent>>,
    evicted_max: HashMap<u64, u64>,
}

static SYNC_TX: LazyLock<broadcast::Sender<SyncEvent>> = LazyLock::new(|| broadcast::channel(128).0);
static SYNC_HISTORY: LazyLock<Mutex<SyncHistory>> = LazyLock::new(|| {
    Mutex::new(SyncHistory {
        events: HashMap::new(),
        evicted_max: HashMap::new(),
    })
});
/// Starts at wall-clock microseconds so event IDs stay ahead of IDs issued before a server restart.
/// Clients persist `Last-Event-ID`; a per-process counter starting at 1 would cause a restarted
/// server to drop every new event until the old cursor is exceeded.
static NEXT_SYNC_ID: LazyLock<AtomicU64> = LazyLock::new(|| {
    let micros = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(1, |duration| u64::try_from(duration.as_micros()).unwrap_or(u64::MAX));
    AtomicU64::new(micros.max(1))
});

pub fn publish_sync(user_id: u64, kind: &str) {
    let Ok(mut history) = SYNC_HISTORY.lock() else {
        tracing::warn!("sync history lock poisoned; dropping sync event");
        return;
    };
    let origin = SYNC_ORIGIN.try_with(Clone::clone).ok().flatten();
    let event = SyncEvent {
        id: NEXT_SYNC_ID.fetch_add(1, Ordering::SeqCst),
        user_id,
        kind: kind.to_string(),
        origin,
    };
    let SyncHistory { events, evicted_max } = &mut *history;
    let queue = events.entry(user_id).or_default();
    if queue.len() >= SYNC_HISTORY_LIMIT
        && let Some(evicted) = queue.pop_front()
    {
        let max = evicted_max.entry(user_id).or_insert(0);
        *max = (*max).max(evicted.id);
    }
    queue.push_back(event.clone());
    let _ = SYNC_TX.send(event);
}

/// Returns buffered events for `user_id` newer than `after_id`, oldest first, and whether a gap
/// exists because earlier events were evicted.
#[must_use]
pub fn replay_sync_events(user_id: u64, after_id: u64) -> SyncReplay {
    SYNC_HISTORY.lock().map_or_else(
        |_| SyncReplay {
            events: Vec::new(),
            gap: false,
        },
        |history| {
            let events = history.events.get(&user_id).map_or_else(Vec::new, |queue| {
                queue.iter().filter(|event| event.id > after_id).cloned().collect()
            });
            let gap = history
                .evicted_max
                .get(&user_id)
                .is_some_and(|evicted| *evicted > after_id);
            SyncReplay { events, gap }
        },
    )
}

#[must_use]
pub fn subscribe_sync() -> broadcast::Receiver<SyncEvent> {
    SYNC_TX.subscribe()
}

#[cfg(test)]
mod tests {
    use super::{SYNC_HISTORY_LIMIT, SYNC_ORIGIN, publish_sync, replay_sync_events};

    #[test]
    fn sync_events_have_monotonic_ids_and_replay_only_newer_events_for_the_user() {
        let user = 9_000_001_u64;
        let other = 9_000_002_u64;
        publish_sync(user, "progress");
        publish_sync(user, "queue");
        publish_sync(other, "bookmarks");
        publish_sync(user, "inbox");

        let all = replay_sync_events(user, 0);
        assert!(all.events.len() >= 3);
        let tail = &all.events[all.events.len() - 3..];
        assert_eq!(tail[0].kind, "progress");
        assert_eq!(tail[1].kind, "queue");
        assert_eq!(tail[2].kind, "inbox");
        assert!(tail[0].id < tail[1].id && tail[1].id < tail[2].id);

        let after_first = replay_sync_events(user, tail[0].id);
        let kinds: Vec<&str> = after_first.events.iter().map(|event| event.kind.as_str()).collect();
        let expected: Vec<&str> = tail[1..].iter().map(|event| event.kind.as_str()).collect();
        assert_eq!(&kinds[kinds.len() - expected.len()..], expected.as_slice());

        let other_events = replay_sync_events(other, 0);
        assert!(other_events.events.iter().all(|event| event.user_id == other));
        assert!(other_events.events.iter().any(|event| event.kind == "bookmarks"));
    }

    #[tokio::test]
    async fn published_sync_events_inherit_request_origin_from_task_local() {
        let user = 9_000_009_u64;
        let plain = replay_sync_events(user, 0);
        publish_sync(user, "plain");
        let baseline = plain.events.last().map_or(0, |event| event.id);
        let plain_events = replay_sync_events(user, baseline);
        assert_eq!(
            plain_events.events.last().and_then(|event| event.origin.as_deref()),
            None
        );

        SYNC_ORIGIN
            .scope(Some("device-123".to_string()), async {
                publish_sync(user, "progress");
            })
            .await;
        let with_origin = replay_sync_events(user, baseline);
        assert_eq!(
            with_origin.events.last().and_then(|event| event.origin.as_deref()),
            Some("device-123")
        );
    }

    #[test]
    fn concurrent_publishes_preserve_monotonic_replay_order() {
        let user = 9_000_005_u64;
        let threads: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(move || {
                    for _ in 0..20 {
                        publish_sync(user, "progress");
                    }
                })
            })
            .collect();
        for thread in threads {
            thread.join().expect("publisher thread should not panic");
        }
        let replay = replay_sync_events(user, 0);
        assert_eq!(replay.events.len(), 160);
        assert!(replay.events.windows(2).all(|pair| pair[0].id < pair[1].id));
    }

    #[test]
    fn replay_reports_a_gap_when_events_were_evicted_per_user() {
        let user = 9_000_003_u64;
        let mut first_id = 0;
        for index in 0..(SYNC_HISTORY_LIMIT + 5) {
            publish_sync(user, if index == 0 { "first" } else { "progress" });
            if index == 0 {
                first_id = replay_sync_events(user, 0).events[0].id;
            }
        }
        let replay = replay_sync_events(user, first_id);
        assert!(replay.gap, "events after first_id were evicted");
        assert_eq!(replay.events.len(), SYNC_HISTORY_LIMIT);
        assert!(replay.events.iter().all(|event| event.id > first_id));
    }
}
