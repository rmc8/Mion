use std::sync::OnceLock;

use laravel::event::Event;
use serde::Serialize;
use tokio::sync::broadcast;

#[derive(Event)]
pub struct ExampleEvent {
    pub id: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncEvent {
    pub user_id: u64,
    pub kind: String,
}

static SYNC_TX: OnceLock<broadcast::Sender<SyncEvent>> = OnceLock::new();

fn sync_sender() -> &'static broadcast::Sender<SyncEvent> {
    SYNC_TX.get_or_init(|| {
        let (tx, _) = broadcast::channel(128);
        tx
    })
}

pub fn publish_sync(user_id: u64, kind: &str) {
    let _ = sync_sender().send(SyncEvent {
        user_id,
        kind: kind.to_string(),
    });
}

#[must_use]
pub fn subscribe_sync() -> broadcast::Receiver<SyncEvent> {
    sync_sender().subscribe()
}
