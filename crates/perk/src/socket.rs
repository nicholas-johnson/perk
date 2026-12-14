//! Live sockets tied to a signed-in user.
//!
//! [`crate::RequestContext::logout_user`] closes every socket registered for
//! that user. The cookie is still only a session id.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::extract::ws::{Message, WebSocket};
use tokio::sync::watch;

/// Shared by every request of one running app.
#[derive(Clone, Default)]
pub struct SocketHub {
    inner: Arc<Mutex<HashMap<String, Vec<watch::Sender<bool>>>>>,
}

impl SocketHub {
    /// A receiver that becomes `true` when `user_id` is signed out everywhere.
    pub fn arm(&self, user_id: &str) -> watch::Receiver<bool> {
        let (tx, rx) = watch::channel(false);
        self.inner.lock().unwrap().entry(user_id.to_owned()).or_default().push(tx);
        rx
    }

    pub fn close_user(&self, user_id: &str) {
        if let Some(txs) = self.inner.lock().unwrap().remove(user_id) {
            for tx in txs {
                let _ = tx.send(true);
            }
        }
    }
}

/// A WebSocket that ends when the user's sessions are destroyed.
pub struct LiveSocket {
    pub socket: WebSocket,
    close: watch::Receiver<bool>,
}

impl LiveSocket {
    pub(crate) fn new(socket: WebSocket, close: watch::Receiver<bool>) -> Self {
        Self { socket, close }
    }

    /// The next message, or `None` when the peer hangs up or the user is signed out.
    pub async fn recv(&mut self) -> Option<Result<Message, axum::Error>> {
        tokio::select! {
            changed = self.close.changed() => {
                if changed.is_ok() {
                    let _ = self.socket.send(Message::Close(None)).await;
                }
                None
            }
            msg = self.socket.recv() => msg,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn logout_signals_the_socket() {
        let hub = SocketHub::default();
        let mut rx = hub.arm("user-1");
        hub.close_user("user-1");
        rx.changed().await.unwrap();
        assert!(*rx.borrow());
    }
}
