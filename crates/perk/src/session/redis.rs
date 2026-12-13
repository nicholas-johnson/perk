//! A session backend several processes can share: Redis, or anything that
//! speaks its protocol (Valkey, KeyDB, Dragonfly). Needs Redis 6.2 or later
//! for `GETEX`.
//!
//! Each session is one key, `<prefix><id>`, holding JSON
//! `{"user_id":…,"csrf":…}`. Redis enforces the idle timeout: every read and
//! write resets the key's expiry, so abandoned sessions disappear by
//! themselves.

use std::collections::BTreeMap;
use std::time::Duration;

use ::redis::aio::{ConnectionManager, ConnectionManagerConfig};
use tokio::sync::OnceCell;

use super::{BackendError, SessionBackend, SessionData};
use crate::app::BoxFut;

const DEFAULT_PREFIX: &str = "perk_session:";

/// Every Redis call is bounded so a stalled server fails the request (the
/// visitor appears signed out) instead of hanging it.
const TIMEOUT: Duration = Duration::from_secs(2);

/// Sessions in Redis. Usually built through
/// [`SessionStore::redis`](super::SessionStore::redis); construct it directly
/// to change the key prefix and pass it to
/// [`SessionStore::custom`](super::SessionStore::custom).
pub struct RedisSessions {
    client: ::redis::Client,
    prefix: String,
    /// Connected on first use, on the session thread's runtime.
    conn: OnceCell<ConnectionManager>,
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Stored {
    user_id: Option<String>,
    csrf: String,
    #[serde(default)]
    values: BTreeMap<String, String>,
}

impl RedisSessions {
    /// Checks the URL but does not connect.
    pub fn new(url: &str) -> Result<Self, BackendError> {
        Ok(Self {
            client: ::redis::Client::open(url)?,
            prefix: DEFAULT_PREFIX.into(),
            conn: OnceCell::new(),
        })
    }

    /// Changes the key prefix (default `perk_session:`), for example to keep two
    /// applications on one Redis database apart.
    pub fn with_prefix(mut self, prefix: impl Into<String>) -> Self {
        self.prefix = prefix.into();
        self
    }

    async fn conn(&self) -> Result<ConnectionManager, BackendError> {
        let conn = self
            .conn
            .get_or_try_init(|| async {
                let config = ConnectionManagerConfig::new()
                    .set_connection_timeout(Some(TIMEOUT))
                    .set_response_timeout(Some(TIMEOUT))
                    .set_number_of_retries(1);
                ConnectionManager::new_with_config(self.client.clone(), config).await
            })
            .await?;
        Ok(conn.clone())
    }

    fn key(&self, id: &str) -> String {
        format!("{}{id}", self.prefix)
    }

    fn user_key(&self, user_id: &str) -> String {
        format!("{}user:{user_id}", self.prefix)
    }
}

fn millis(idle: Duration) -> u64 {
    u64::try_from(idle.as_millis()).unwrap_or(u64::MAX).max(1)
}

fn encode(data: &SessionData) -> Result<String, BackendError> {
    Ok(serde_json::to_string(&Stored {
        user_id: data.user_id.clone(),
        csrf: data.csrf.clone(),
        values: data.values.clone(),
    })?)
}

impl SessionBackend for RedisSessions {
    fn get<'a>(&'a self, id: &'a str, idle: Duration) -> BoxFut<'a, Result<Option<SessionData>, BackendError>> {
        Box::pin(async move {
            let mut conn = self.conn().await?;
            let raw: Option<String> = ::redis::cmd("GETEX")
                .arg(self.key(id))
                .arg("PX")
                .arg(millis(idle))
                .query_async(&mut conn)
                .await?;
            let Some(raw) = raw else { return Ok(None) };
            let stored: Stored = serde_json::from_str(&raw)?;
            Ok(Some(SessionData {
                user_id: stored.user_id,
                csrf: stored.csrf,
                values: stored.values,
            }))
        })
    }

    fn put<'a>(&'a self, id: &'a str, data: &'a SessionData, idle: Duration) -> BoxFut<'a, Result<(), BackendError>> {
        Box::pin(async move {
            let value = encode(data)?;
            let mut conn = self.conn().await?;
            let previous: Option<String> = ::redis::cmd("GET").arg(self.key(id)).query_async(&mut conn).await?;
            let old_user = previous.as_deref().and_then(user_of);
            let mut pipe = ::redis::pipe();
            pipe.atomic();
            if let Some(old_user) = old_user {
                pipe.cmd("SREM").arg(self.user_key(&old_user)).arg(id).ignore();
            }
            pipe.cmd("SET").arg(self.key(id)).arg(value).arg("PX").arg(millis(idle)).ignore();
            if let Some(user) = &data.user_id {
                pipe.cmd("SADD").arg(self.user_key(user)).arg(id).ignore();
            }
            let () = pipe.query_async(&mut conn).await?;
            Ok(())
        })
    }

    fn delete<'a>(&'a self, id: &'a str) -> BoxFut<'a, Result<(), BackendError>> {
        Box::pin(async move {
            let mut conn = self.conn().await?;
            let previous: Option<String> = ::redis::cmd("GET").arg(self.key(id)).query_async(&mut conn).await?;
            let mut pipe = ::redis::pipe();
            pipe.atomic();
            if let Some(user) = previous.as_deref().and_then(user_of) {
                pipe.cmd("SREM").arg(self.user_key(&user)).arg(id).ignore();
            }
            pipe.cmd("DEL").arg(self.key(id)).ignore();
            let () = pipe.query_async(&mut conn).await?;
            Ok(())
        })
    }

    fn delete_user<'a>(&'a self, user_id: &'a str) -> BoxFut<'a, Result<(), BackendError>> {
        Box::pin(async move {
            let mut conn = self.conn().await?;
            let ids: Vec<String> = ::redis::cmd("SMEMBERS").arg(self.user_key(user_id)).query_async(&mut conn).await?;
            let mut pipe = ::redis::pipe();
            pipe.atomic();
            for id in &ids {
                pipe.cmd("DEL").arg(self.key(id)).ignore();
            }
            pipe.cmd("DEL").arg(self.user_key(user_id)).ignore();
            let () = pipe.query_async(&mut conn).await?;
            Ok(())
        })
    }

    /// Deletes the old key and writes the new one in one `MULTI`/`EXEC`, so no
    /// other process sees both or neither.
    fn rotate<'a>(
        &'a self,
        old: Option<&'a str>,
        new: &'a str,
        data: &'a SessionData,
        idle: Duration,
    ) -> BoxFut<'a, Result<(), BackendError>> {
        Box::pin(async move {
            let value = encode(data)?;
            let mut conn = self.conn().await?;
            let old_user = match old {
                Some(old) => {
                    let previous: Option<String> = ::redis::cmd("GET").arg(self.key(old)).query_async(&mut conn).await?;
                    previous.as_deref().and_then(user_of)
                }
                None => None,
            };
            let mut pipe = ::redis::pipe();
            pipe.atomic();
            if let Some(old) = old {
                pipe.cmd("DEL").arg(self.key(old)).ignore();
            }
            if let Some(old_user) = old_user {
                pipe.cmd("SREM").arg(self.user_key(&old_user)).arg(old.unwrap()).ignore();
            }
            pipe.cmd("SET").arg(self.key(new)).arg(value).arg("PX").arg(millis(idle)).ignore();
            if let Some(user) = &data.user_id {
                pipe.cmd("SADD").arg(self.user_key(user)).arg(new).ignore();
            }
            let () = pipe.query_async(&mut conn).await?;
            Ok(())
        })
    }
}

fn user_of(raw: &str) -> Option<String> {
    let stored: Stored = serde_json::from_str(raw).ok()?;
    stored.user_id
}
