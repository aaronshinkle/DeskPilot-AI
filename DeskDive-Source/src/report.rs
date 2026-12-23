//! Short lines for the window's console, kept until the window fetches them.
use std::{collections::VecDeque, sync::Mutex};

use tokio::sync::Notify;

pub struct Reports(Mutex<VecDeque<String>>, Notify);

impl Reports {
    #[allow(clippy::new_without_default)]
    pub const fn new() -> Self {
        Self(Mutex::new(VecDeque::new()), Notify::const_new())
    }

    pub fn push(&self, text: String) {
        let mut list = self.0.lock().unwrap_or_else(|p| p.into_inner());
        if list.len() == 200 {
            list.pop_front();
        }
        list.push_back(text);
        drop(list);
        self.1.notify_one();
    }

    pub fn take(&self) -> Option<String> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).pop_front()
    }

    /// Waits for the next line. Can be dropped and called again without losing one.
    pub async fn next(&self) -> String {
        loop {
            if let Some(text) = self.take() {
                return text;
            }
            self.1.notified().await;
        }
    }
}
