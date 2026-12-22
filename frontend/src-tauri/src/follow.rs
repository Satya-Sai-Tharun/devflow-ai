//! The follows the window has open.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use devflow_engine::Engine;
use devflow_engine::wire::FollowEvent;
use tauri::async_runtime::JoinHandle;
use tauri::ipc::Channel;

#[derive(Default)]
pub struct Follows {
    next: AtomicU32,
    open: Mutex<HashMap<u32, JoinHandle<()>>>,
}

impl Follows {
    pub fn start(
        &self,
        engine: Arc<Engine>,
        task: String,
        after_seq: i64,
        channel: Channel<FollowEvent>,
    ) -> u32 {
        let id = self.next.fetch_add(1, Relaxed);
        let following = tauri::async_runtime::spawn(async move {
            // A send fails once the window is gone, which ends the follow.
            let send = |event| channel.send(event).is_ok();
            let _ = engine.follow(&task, after_seq, send).await;
        });
        if let Ok(mut open) = self.open.lock() {
            open.retain(|_, follow| !follow.inner().is_finished());
            open.insert(id, following);
        }
        id
    }

    pub fn stop(&self, id: u32) {
        if let Some(follow) = self.open.lock().ok().and_then(|mut open| open.remove(&id)) {
            follow.abort();
        }
    }
}
