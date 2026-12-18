//! Minimal ESI HTTP client: response caching (Expires + ETag), X-Pages paging,
//! and backing off when the ESI error budget runs low.

use anyhow::{anyhow, Context, Result};
use reqwest::{header, StatusCode};
use serde::de::DeserializeOwned;
use std::collections::HashMap;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime};
use tokio::sync::Mutex;

const BASE_URL: &str = "https://esi.evetech.net/latest";
const USER_AGENT: &str = concat!(
    "MarketToolbox/",
    env!("CARGO_PKG_VERSION"),
    " (EVE Online market helper; github.com/MrWildGear/MarketTools)"
);
/// Stop making requests when fewer than this many errors remain in the window.
const ERROR_BUDGET_FLOOR: i64 = 10;

#[derive(Clone)]
struct CachedPage {
    etag: Option<String>,
    expires: SystemTime,
    body: String,
    pages: u32,
}

pub struct EsiClient {
    http: reqwest::Client,
    cache: Mutex<HashMap<String, CachedPage>>,
    errors_remaining: AtomicI64,
    /// Unix seconds until which requests are paused because of the error budget.
    paused_until: AtomicI64,
}

impl EsiClient {
    pub fn new() -> Result<Self> {
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(Duration::from_secs(20))
            .build()?;
        Ok(Self {
            http,
            cache: Mutex::new(HashMap::new()),
            errors_remaining: AtomicI64::new(100),
            paused_until: AtomicI64::new(0),
        })
    }

    /// GET a single page, retrying when ESI or Tranquility is briefly
    /// unavailable (502/503/504 or no response): after 2 s, then 5 s.
    async fn get_page(&self, path: &str, page: u32, token: Option<&str>) -> Result<CachedPage> {
        let mut delays = RETRY_DELAYS.iter();
        loop {
            match self.fetch_page(path, page, token).await {
                Err(e) if e.downcast_ref::<Transient>().is_some() => match delays.next() {
                    Some(d) => {
                        eprintln!("{e}; retrying in {}s", d.as_secs());
                        tokio::time::sleep(*d).await;
                    }
                    None => return Err(e),
                },
                other => return other,
            }
        }
    }

    /// One attempt at GET a single page. `token` is an SSO access token for authed routes.
    async fn fetch_page(&self, path: &str, page: u32, token: Option<&str>) -> Result<CachedPage> {
        let now_secs = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let paused = self.paused_until.load(Ordering::Relaxed);
        if paused > now_secs {
            return Err(anyhow!("ESI error budget low; paused for {}s", paused - now_secs));
        }

        let sep = if path.contains('?') { '&' } else { '?' };
        let url = format!("{BASE_URL}{path}{sep}datasource=tranquility&page={page}");
        // Authed responses are per character, so the token's owner is part of
        // the path already (e.g. /characters/{id}/...). Key on URL alone.
        let cached = self.cache.lock().await.get(&url).cloned();
        if let Some(c) = &cached {
            if c.expires > SystemTime::now() {
                return Ok(c.clone());
            }
        }

        let mut req = self.http.get(&url);
        if let Some(t) = token {
            req = req.bearer_auth(t);
        }
        if let Some(etag) = cached.as_ref().and_then(|c| c.etag.clone()) {
            req = req.header(header::IF_NONE_MATCH, etag);
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) if e.is_timeout() || e.is_connect() => {
                return Err(anyhow!(Transient(format!("No answer from ESI for {path}: {e}"))));
            }
            Err(e) => return Err(anyhow!(e).context(format!("GET {url}"))),
        };

        let headers = resp.headers().clone();
        if let Some(remain) = header_i64(&headers, "x-esi-error-limit-remain") {
            self.errors_remaining.store(remain, Ordering::Relaxed);
            if remain < ERROR_BUDGET_FLOOR {
                let reset = header_i64(&headers, "x-esi-error-limit-reset").unwrap_or(60);
                self.paused_until.store(now_secs + reset, Ordering::Relaxed);
            }
        }
        let expires = headers
            .get(header::EXPIRES)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| httpdate::parse_http_date(v).ok())
            .unwrap_or_else(|| SystemTime::now() + Duration::from_secs(60));
        let pages = header_i64(&headers, "x-pages").unwrap_or(1).max(1) as u32;
        let etag = headers
            .get(header::ETAG)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);

        let status = resp.status();
        let entry = if status == StatusCode::NOT_MODIFIED {
            let c = cached.ok_or_else(|| anyhow!("304 without cached body for {url}"))?;
            CachedPage { expires, ..c }
        } else if status.is_success() {
            CachedPage {
                etag,
                expires,
                body: resp.text().await?,
                pages,
            }
        } else {
            let body = resp.text().await.unwrap_or_default();
            let message = format!("ESI {status} for {path}: {body}");
            if matches!(
                status,
                StatusCode::BAD_GATEWAY | StatusCode::SERVICE_UNAVAILABLE | StatusCode::GATEWAY_TIMEOUT
            ) {
                return Err(anyhow!(Transient(message)));
            }
            return Err(anyhow!(message));
        };

        self.cache.lock().await.insert(url, entry.clone());
        Ok(entry)
    }

    pub async fn get<T: DeserializeOwned>(&self, path: &str, token: Option<&str>) -> Result<T> {
        let page = self.get_page(path, 1, token).await?;
        serde_json::from_str(&page.body).with_context(|| format!("decoding {path}"))
    }

    /// GET every page of a paged list endpoint and concatenate the results.
    pub async fn get_all_pages<T: DeserializeOwned>(
        &self,
        path: &str,
        token: Option<&str>,
    ) -> Result<Vec<T>> {
        let first = self.get_page(path, 1, token).await?;
        let mut out: Vec<T> =
            serde_json::from_str(&first.body).with_context(|| format!("decoding {path}"))?;
        for p in 2..=first.pages {
            let page = self.get_page(path, p, token).await?;
            let mut items: Vec<T> = serde_json::from_str(&page.body)
                .with_context(|| format!("decoding {path} page {p}"))?;
            out.append(&mut items);
        }
        Ok(out)
    }

    /// POST a JSON body to a public route and decode the answer.
    pub async fn post_json<B: serde::Serialize, T: DeserializeOwned>(&self, path: &str, body: &B) -> Result<T> {
        let url = format!("{BASE_URL}{path}?datasource=tranquility");
        let resp = self.http.post(&url).json(body).send().await?;
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        if !status.is_success() {
            return Err(anyhow!("ESI {status} for {path}: {text}"));
        }
        serde_json::from_str(&text).with_context(|| format!("decoding {path}"))
    }

    /// POST with no body to an authed route (e.g. the in-game UI routes).
    pub async fn post_empty(&self, path: &str, token: &str) -> Result<()> {
        let sep = if path.contains('?') { '&' } else { '?' };
        let url = format!("{BASE_URL}{path}{sep}datasource=tranquility");
        let resp = self
            .http
            .post(&url)
            .bearer_auth(token)
            .header(header::CONTENT_LENGTH, "0")
            .send()
            .await?;
        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(anyhow!("ESI {status} for {path}: {body}"));
        }
        Ok(())
    }
}

/// Waits before each retry of a request that ESI could not answer in time.
const RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(5)];

/// An error worth retrying: ESI or the game server was briefly unavailable.
#[derive(Debug)]
pub struct Transient(pub String);

impl std::fmt::Display for Transient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Transient {}

fn header_i64(headers: &header::HeaderMap, name: &str) -> Option<i64> {
    headers.get(name)?.to_str().ok()?.trim().parse().ok()
}
