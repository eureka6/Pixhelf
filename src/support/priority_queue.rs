use std::{
    collections::{HashSet, VecDeque},
    sync::Mutex,
};

use tokio::sync::Notify;

use super::mutex_lock;

/// A deduplicating two-level queue shared by thumbnail and embedding workers.
#[derive(Default)]
pub(crate) struct PriorityQueue {
    state: Mutex<QueueState>,
    notify: Notify,
}

#[derive(Default)]
struct QueueState {
    urgent: VecDeque<String>,
    background: VecDeque<String>,
    queued: HashSet<String>,
}

impl PriorityQueue {
    pub(crate) fn retain(&self, valid_ids: &HashSet<&str>) {
        let mut state = mutex_lock(&self.state);
        state.urgent.retain(|id| valid_ids.contains(id.as_str()));
        state
            .background
            .retain(|id| valid_ids.contains(id.as_str()));
        state.queued.retain(|id| valid_ids.contains(id.as_str()));
    }

    pub(crate) fn push_urgent(&self, id: String) {
        {
            let mut state = mutex_lock(&self.state);
            if state.queued.contains(&id) {
                let Some(position) = state.background.iter().position(|queued| queued == &id)
                else {
                    return;
                };
                state.background.remove(position);
            } else {
                state.queued.insert(id.clone());
            }
            state.urgent.push_back(id);
        }
        self.notify.notify_one();
    }

    pub(crate) fn push_background(&self, id: String) {
        let inserted = {
            let mut state = mutex_lock(&self.state);
            let inserted = state.queued.insert(id.clone());
            if inserted {
                state.background.push_back(id);
            }
            inserted
        };
        if inserted {
            self.notify.notify_one();
        }
    }

    pub(crate) async fn pop(&self) -> String {
        loop {
            // Register before inspecting the queue so a producer cannot notify
            // between the empty check and this worker going to sleep.
            let notified = self.notify.notified();
            tokio::pin!(notified);
            notified.as_mut().enable();
            if let Some(id) = self.try_pop() {
                return id;
            }
            notified.as_mut().await;
        }
    }

    pub(crate) fn try_pop(&self) -> Option<String> {
        let mut state = mutex_lock(&self.state);
        let id = state
            .urgent
            .pop_front()
            .or_else(|| state.background.pop_front())?;
        state.queued.remove(&id);
        Some(id)
    }
}
