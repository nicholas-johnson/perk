//! One Preference record, keyed by app, server, session (or guest), optional
//! scope and key. Never store credentials here. The caller isolates records
//! and cancels active requests when identity changes.
//!
//! Restore through input before observing edits. The value is text. Edits
//! persist locally before any POST. With an action, debounce by key and
//! POST key, value and write_id without navigating. Each edit gets a unique
//! write_id. Reuse it on retry so a server can recognise a duplicate.
//! Only retryable actions persist the pending id alongside the value.
//! A change to retry explicitly requests another attempt, while lifecycle
//! boundaries may flush the most recent value. Status events carry queued,
//! saving, saved, retrying or failed. A stale response cannot clear a newer
//! edit or report success for it.

#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub local: String,
    pub pending: Option<String>,
    pub active: Option<String>,
}

impl Record {
    /// An edit to a network-backed preference queues the latest value only.
    pub fn edit(&mut self, id: &str, value: &str) {
        self.local = value.to_owned();
        self.pending = Some(id.to_owned());
    }

    /// Begin at most one request at a time for this record.
    pub fn begin(&mut self) -> Option<(&str, &str)> {
        if self.active.is_some() {
            return None;
        }
        self.active.clone_from(&self.pending);
        Some((self.active.as_deref()?, &self.local))
    }

    /// Return true only for a result the current UI should display.
    pub fn finish(&mut self, id: &str, success: bool, retryable: bool) -> bool {
        if self.active.as_deref() != Some(id) {
            return false;
        }
        self.active = None;
        if self.pending.as_deref() != Some(id) {
            return false;
        }
        if success || !retryable {
            self.pending = None;
        }
        true
    }

    pub fn restart(&mut self, retryable: bool) {
        self.active = None;
        if !retryable {
            self.pending = None;
        }
    }
}
