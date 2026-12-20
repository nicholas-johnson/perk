//! In-memory accounts or a loopback REST service for deployment tests.

use reqwest::{Client, Response, StatusCode};
use serde::Deserialize;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use perk::Error;

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRecord {
    pub id: String,
    pub display_name: String,
    /// Present upstream, never sent to the browser.
    pub email: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityRecord {
    pub account_id: String,
    pub description: String,
}

pub struct AccountsService {
    remote: Option<(Client, SocketAddr)>,
    accounts: Mutex<HashMap<String, AccountRecord>>,
    activity: Vec<ActivityRecord>,
    latency: Duration,
    /// `GET /accounts/{id}` calls.
    pub account_reads: AtomicUsize,
    /// `GET /accounts/{id}/activity` calls.
    pub activity_reads: AtomicUsize,
}

impl AccountsService {
    pub fn demo(latency: Duration) -> Self {
        let acct = |id: &str, name: &str| {
            (
                id.to_owned(),
                AccountRecord {
                    id: id.into(),
                    display_name: name.into(),
                    email: format!("{id}@example.com"),
                },
            )
        };
        let act = |id: &str, d: &str| ActivityRecord {
            account_id: id.into(),
            description: d.into(),
        };
        Self {
            remote: None,
            accounts: Mutex::new(HashMap::from([
                acct("alice", "Alice Liddell"),
                acct("bob", "Bob Marley"),
            ])),
            activity: vec![
                act("alice", "Signed in from a new browser"),
                act("alice", "Changed notification settings"),
                act("alice", "Downloaded March invoice"),
                act("bob", "Added a payment method"),
                act("bob", "Invited a teammate"),
            ],
            latency,
            account_reads: AtomicUsize::new(0),
            activity_reads: AtomicUsize::new(0),
        }
    }

    /// The fixture uses plain HTTP and synthetic data on the loopback interface only.
    pub fn http(addr: SocketAddr) -> Result<Self, Error> {
        if !addr.ip().is_loopback() {
            return Err(Error::BadRequest(
                "Expected a loopback accounts address".into(),
            ));
        }
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_millis(500))
            .build()
            .map_err(Error::internal)?;
        Ok(Self {
            remote: Some((client, addr)),
            ..Self::demo(Duration::ZERO)
        })
    }

    /// `GET /accounts/{id}`
    pub async fn get(&self, id: &str) -> Result<AccountRecord, Error> {
        self.account_reads.fetch_add(1, Ordering::SeqCst);
        if let Some((client, addr)) = &self.remote {
            let record: AccountRecord = read(client.get(endpoint(*addr, id)?)).await?;
            if record.id != id {
                return Err(unavailable());
            }
            return Ok(record);
        }
        tokio::time::sleep(self.latency).await;
        self.accounts
            .lock()
            .unwrap()
            .get(id)
            .cloned()
            .ok_or(Error::NotFound)
    }

    /// `GET /accounts/{id}/activity`
    pub async fn activity(&self, id: &str) -> Result<Vec<ActivityRecord>, Error> {
        self.activity_reads.fetch_add(1, Ordering::SeqCst);
        if let Some((client, addr)) = &self.remote {
            let records: Vec<ActivityRecord> =
                read(client.get(format!("{}/activity", endpoint(*addr, id)?))).await?;
            if records.iter().any(|r| r.account_id != id) {
                return Err(unavailable());
            }
            return Ok(records);
        }
        tokio::time::sleep(self.latency).await;
        Ok(self
            .activity
            .iter()
            .filter(|a| a.account_id == id)
            .cloned()
            .collect())
    }

    /// `PATCH /accounts/{id}` with `{ "displayName": … }`
    pub async fn update_display_name(&self, id: &str, name: &str) -> Result<(), Error> {
        if let Some((client, addr)) = &self.remote {
            let request = client
                .patch(endpoint(*addr, id)?)
                .json(&serde_json::json!({"displayName": name}));
            send(request).await?;
            return Ok(());
        }
        tokio::time::sleep(self.latency).await;
        let mut map = self.accounts.lock().unwrap();
        let rec = map.get_mut(id).ok_or(Error::NotFound)?;
        rec.display_name = name.to_owned();
        Ok(())
    }
}

fn endpoint(addr: SocketAddr, id: &str) -> Result<String, Error> {
    match id {
        "alice" | "bob" => Ok(format!("http://{addr}/accounts/{id}")),
        _ => Err(Error::NotFound),
    }
}

fn unavailable() -> Error {
    Error::Upstream("accounts service unavailable".into())
}

async fn send(request: reqwest::RequestBuilder) -> Result<Response, Error> {
    let response = request.send().await.map_err(|_| unavailable())?;
    match response.status() {
        StatusCode::NOT_FOUND => Err(Error::NotFound),
        status if status.is_success() => Ok(response),
        _ => Err(unavailable()),
    }
}

async fn read<T: serde::de::DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> Result<T, Error> {
    let mut response = send(request).await?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| unavailable())? {
        if body.len() + chunk.len() > 64 * 1024 {
            return Err(unavailable());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| unavailable())
}
