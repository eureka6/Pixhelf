use std::collections::{HashMap, VecDeque};

/// A small string-keyed LRU cache. Keeping ordering here avoids the arbitrary
/// HashMap eviction previously repeated by ranking and descriptor caches.
pub(crate) struct BoundedCache<V> {
    capacity: usize,
    entries: HashMap<String, V>,
    order: VecDeque<String>,
}

impl<V> BoundedCache<V> {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    pub(crate) fn get_cloned(&mut self, key: &str) -> Option<V>
    where
        V: Clone,
    {
        let value = self.entries.get(key)?.clone();
        self.touch(key);
        Some(value)
    }

    /// Read without changing recency. This keeps lookups O(1) for large,
    /// scan-heavy caches where insertion-order eviction is sufficient.
    pub(crate) fn peek_cloned(&self, key: &str) -> Option<V>
    where
        V: Clone,
    {
        self.entries.get(key).cloned()
    }

    pub(crate) fn insert(&mut self, key: String, value: V) {
        if self.entries.contains_key(&key) {
            self.order.retain(|cached| cached != &key);
        } else if self.entries.len() >= self.capacity
            && let Some(oldest) = self.order.pop_front()
        {
            self.entries.remove(&oldest);
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, value);
    }

    fn touch(&mut self, key: &str) {
        self.order.retain(|cached| cached != key);
        self.order.push_back(key.to_owned());
    }
}
