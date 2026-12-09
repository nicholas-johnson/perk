//! The lists. One vector per session id, forgotten when the process stops.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone)]
pub struct Task {
    pub id: u64,
    pub text: String,
    pub done: bool,
}

pub struct Board {
    next: AtomicU64,
    lists: Mutex<HashMap<String, Vec<Task>>>,
}

impl Default for Board {
    fn default() -> Self {
        Self {
            next: AtomicU64::new(1),
            lists: Mutex::new(HashMap::new()),
        }
    }
}

impl Board {
    pub fn tasks(&self, key: &str) -> Vec<Task> {
        self.lists
            .lock()
            .unwrap()
            .get(key)
            .cloned()
            .unwrap_or_default()
    }

    pub fn add(&self, key: &str, text: String) {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.lists
            .lock()
            .unwrap()
            .entry(key.to_owned())
            .or_default()
            .push(Task {
                id,
                text,
                done: false,
            });
    }

    pub fn toggle(&self, key: &str, id: u64) {
        if let Some(task) = self
            .lists
            .lock()
            .unwrap()
            .get_mut(key)
            .and_then(|list| list.iter_mut().find(|t| t.id == id))
        {
            task.done = !task.done;
        }
    }

    pub fn delete(&self, key: &str, id: u64) {
        if let Some(list) = self.lists.lock().unwrap().get_mut(key) {
            list.retain(|t| t.id != id);
        }
    }

    pub fn clear_done(&self, key: &str) {
        if let Some(list) = self.lists.lock().unwrap().get_mut(key) {
            list.retain(|t| !t.done);
        }
    }
}
