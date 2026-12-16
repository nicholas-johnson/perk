//! A multiline TextField uses the same input handler as a single-line field,
//! preserving embedded newlines. Rows default to 4 (2 through 20).
//!
//! FilePicker uses a platform document picker. It accepts all files by default,
//! or images with accept="image/*". Bound the actual bytes read even when
//! provider metadata omits the size. A valid selection starts a multipart
//! POST to the declared action with one named file and current text fields.
//! Never put local paths in form fields. The server applies its own limits,
//! checks file contents and authorises the action.
//!
//! The picker dispatches status without resetting other widgets. Only an
//! explicit retry after failure sends retained data. Do not persist the
//! file across screens, identity changes or restarts.

pub const DEFAULT_MAX_BYTES: usize = 1024 * 1024;
pub const MAX_BYTES: usize = 16 * DEFAULT_MAX_BYTES;
pub const DEFAULT_ROWS: usize = 4;

#[derive(Default, Debug)]
pub struct Selection {
    pub retained: bool,
    pub status: &'static str,
}

impl Selection {
    pub fn cancel(&mut self) {
        self.status = "cancelled";
    }

    pub fn pick(&mut self, bytes: usize, limit: usize) {
        self.retained = bytes <= limit.min(MAX_BYTES);
        self.status = if self.retained {
            "uploading"
        } else {
            "tooLarge"
        };
    }

    pub fn finish(&mut self, success: bool) {
        if self.status == "uploading" {
            self.retained = !success;
            self.status = if success { "uploaded" } else { "failed" };
        }
    }

    pub fn retry(&mut self) {
        if self.retained {
            self.status = "uploading";
        }
    }
}
