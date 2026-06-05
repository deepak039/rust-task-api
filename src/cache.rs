use std::collections::HashMap;
use std::sync::Mutex;

use crate::models::Task;

/// Simple per-user in-memory cache for view-my-tasks.
///
/// NOTE: in-memory only — cache lives in the process and is lost on restart,
/// and is not shared across instances. Redis would be the production choice;
/// this is the documented limitation for the local assignment.
#[derive(Default)]
pub struct TaskCache {
    inner: Mutex<HashMap<String, Vec<Task>>>,
}

impl TaskCache {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, user_id: &str) -> Option<Vec<Task>> {
        self.inner.lock().unwrap().get(user_id).cloned()
    }

    pub fn set(&self, user_id: &str, tasks: Vec<Task>) {
        self.inner
            .lock()
            .unwrap()
            .insert(user_id.to_string(), tasks);
    }

    pub fn invalidate(&self, user_id: &str) {
        self.inner.lock().unwrap().remove(user_id);
    }
}
