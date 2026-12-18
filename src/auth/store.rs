use std::{
    collections::HashMap,
    fmt,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use tower_sessions::{
    SessionStore,
    cookie::time::OffsetDateTime,
    session::{Id, Record},
    session_store,
};

use crate::support::mutex_lock;

const MAX_SESSIONS: usize = 128;
pub const IDLE_TIMEOUT: Duration = Duration::from_secs(12 * 60 * 60);
const ABSOLUTE_TIMEOUT: Duration = Duration::from_secs(7 * 24 * 60 * 60);

struct StoredSession {
    record: Record,
    created: Instant,
    last_seen: Instant,
}

impl StoredSession {
    fn active(&self, now: Instant) -> bool {
        now.duration_since(self.created) < ABSOLUTE_TIMEOUT
            && now.duration_since(self.last_seen) < IDLE_TIMEOUT
            && self.record.expiry_date > OffsetDateTime::now_utc()
    }
}

/// Single-process sessions: bounded memory, monotonic lifetimes, and no resurrection after logout.
#[derive(Clone, Default)]
pub struct SessionMemory(Arc<Mutex<HashMap<Id, StoredSession>>>);

impl SessionMemory {
    pub(super) fn revoke_all(&self) {
        mutex_lock(&self.0).clear();
    }
}

impl fmt::Debug for SessionMemory {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SessionMemory")
            .field("count", &mutex_lock(&self.0).len())
            .finish()
    }
}

#[async_trait]
impl SessionStore for SessionMemory {
    async fn create(&self, record: &mut Record) -> session_store::Result<()> {
        let now = Instant::now();
        let mut sessions = mutex_lock(&self.0);
        sessions.retain(|_, session| session.active(now));
        while sessions.contains_key(&record.id) {
            record.id = Id::default();
        }
        if sessions.len() >= MAX_SESSIONS
            && let Some(oldest) = sessions
                .iter()
                .min_by_key(|(_, session)| session.last_seen)
                .map(|(id, _)| *id)
        {
            sessions.remove(&oldest);
        }
        sessions.insert(
            record.id,
            StoredSession {
                record: record.clone(),
                created: now,
                last_seen: now,
            },
        );
        Ok(())
    }

    async fn save(&self, record: &Record) -> session_store::Result<()> {
        let now = Instant::now();
        let mut sessions = mutex_lock(&self.0);
        if let Some(existing) = sessions.get_mut(&record.id) {
            if existing.active(now) {
                existing.record = record.clone();
                existing.last_seen = now;
            } else {
                sessions.remove(&record.id);
            }
        }
        // An in-flight request may finish after logout. Updating must never recreate its session.
        Ok(())
    }

    async fn load(&self, id: &Id) -> session_store::Result<Option<Record>> {
        let mut sessions = mutex_lock(&self.0);
        if sessions
            .get(id)
            .is_some_and(|session| !session.active(Instant::now()))
        {
            sessions.remove(id);
        }
        Ok(sessions.get(id).map(|session| session.record.clone()))
    }

    async fn delete(&self, id: &Id) -> session_store::Result<()> {
        mutex_lock(&self.0).remove(id);
        Ok(())
    }
}
