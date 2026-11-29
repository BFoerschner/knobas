//! What the fixture asks of the SDK's HTTP client by name (#2688, #2689),
//! so the host's tests see the client's own readings through the host,
//! against a local listener. Config keys, each read in every build:
//!
//! * **`"client_send": {"method": "POST", "url": "<url>", "cap": <bytes>}`**
//!   makes `test_connection` send one request with [`Client::send`] (a write
//!   carries a small JSON body; `cap` is the body cap, the client's default
//!   when left out; `"once": true` marks a read sent once) and answer
//!   `{"status", "url", "body"}` in `detail`, or the client's error as it is.
//! * **`"client_walk": "<url>"`** makes `test_connection` walk
//!   `<url>?page=1, 2, …` with the client's [`PageNumber`] walk, each page a
//!   JSON array, and answer `{"rows": [...], "pages": n}`.
//! * **`"client_at_once": ["<url>", ...]`** makes `test_connection` send
//!   every URL with [`Client::send_all`] and answer each one's
//!   `{"status", "body"}` or `{"error"}`, in order.
//! * **`"sync_at_once": ["<url>", ...]`** makes `sync` send every URL with
//!   [`Client::send_all`] before it hands its first item, and fail with the
//!   first error among the answers.

use knobas_adapter_sdk::http::walk::{PageNumber, PageWalk, Walked};
use knobas_adapter_sdk::http::{Client, Method};
use knobas_adapter_sdk::{ConnectionInfo, SourceError};

/// What the config asks of the client.
#[derive(Default)]
pub struct Asks {
    send: Option<serde_json::Value>,
    walk: Option<String>,
    at_once: Option<Vec<String>>,
    sync_at_once: Option<Vec<String>>,
}

/// This module's config keys.
pub const KEYS: [&str; 4] = [
    "client_send",
    "client_walk",
    "client_at_once",
    "sync_at_once",
];

impl Asks {
    pub fn read(config: &serde_json::Value) -> Self {
        let urls = |key: &str| {
            config.get(key).and_then(|v| v.as_array()).map(|urls| {
                urls.iter()
                    .filter_map(|u| u.as_str().map(str::to_owned))
                    .collect()
            })
        };
        Self {
            send: config.get("client_send").cloned(),
            walk: config
                .get("client_walk")
                .and_then(|v| v.as_str())
                .map(str::to_owned),
            at_once: urls("client_at_once"),
            sync_at_once: urls("sync_at_once"),
        }
    }

    /// `test_connection`'s answer, when the config asks the client for one.
    pub fn test_connection(&self) -> Option<Result<ConnectionInfo, SourceError>> {
        let detail = if let Some(send) = &self.send {
            one(send)
        } else if let Some(url) = &self.walk {
            walk(url)
        } else if let Some(urls) = &self.at_once {
            Ok(at_once(urls))
        } else {
            return None;
        };
        Some(detail.map(|detail| ConnectionInfo {
            account: None,
            server_version: None,
            secret_expires_at: None,
            detail: Some(detail.to_string()),
            discovered: Default::default(),
        }))
    }

    /// The requests `sync` sends together before its first item.
    pub fn before_sync(&self) -> Result<(), SourceError> {
        let Some(urls) = &self.sync_at_once else {
            return Ok(());
        };
        let client = Client::new("");
        client
            .send_all(urls.iter().map(|url| client.get(url)))
            .into_iter()
            .try_for_each(|answer| answer.map(drop))
    }
}

fn one(ask: &serde_json::Value) -> Result<serde_json::Value, SourceError> {
    let method = match ask["method"].as_str().unwrap_or("GET") {
        "GET" => Method::Get,
        "HEAD" => Method::Head,
        "POST" => Method::Post,
        "PUT" => Method::Put,
        "PATCH" => Method::Patch,
        "DELETE" => Method::Delete,
        other => return Err(SourceError::protocol(format!("no method {other}"))),
    };
    let mut client = Client::new("");
    if let Some(cap) = ask["cap"].as_u64() {
        client = client.with_max_body(cap);
    }
    let mut request = client.request(method, ask["url"].as_str().unwrap_or_default());
    if !method.is_read() {
        request = request.json(&serde_json::json!({ "berth": 7 }));
    }
    if ask["once"] == true {
        request = request.sent_once();
    }
    let response = client.send(request)?;
    Ok(serde_json::json!({
        "status": response.status,
        "url": response.url,
        "body": response.text(),
    }))
}

fn walk(url: &str) -> Result<serde_json::Value, SourceError> {
    let client = Client::new("");
    let mut walk = PageWalk::new(PageNumber, 50, |page: u32| {
        client
            .send(client.get(url).query(&[("page", &page.to_string())]))?
            .json::<Vec<serde_json::Value>>()
    });
    let mut rows = Vec::new();
    let mut pages = 0;
    loop {
        match walk.next()? {
            Walked::Page(page) => {
                pages += 1;
                rows.extend(page);
            }
            Walked::End => break,
            Walked::Capped => return Err(SourceError::protocol("more than 50 pages")),
        }
    }
    Ok(serde_json::json!({ "rows": rows, "pages": pages }))
}

fn at_once(urls: &[String]) -> serde_json::Value {
    let client = Client::new("");
    let answers = client.send_all(urls.iter().map(|url| client.get(url)));
    answers
        .into_iter()
        .map(|answer| match answer {
            Ok(response) => serde_json::json!({
                "status": response.status,
                "body": response.text(),
            }),
            Err(error) => serde_json::json!({ "error": format!("{error:?}") }),
        })
        .collect()
}
