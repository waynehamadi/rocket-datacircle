use std::{sync::Arc, time::Duration};

use bytes::Bytes;
use reqwest::{
    StatusCode, Url,
    header::{ACCEPT, RETRY_AFTER, USER_AGENT},
};
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::{
    Error,
    types::{Api, BestPlans, PlanSearch, Provider, ProviderPlans, Search},
};

/// The API's address.
pub const BASE_URL: &str = "https://api.datacircle.dev/v1";

const AGENT: &str = concat!("rocket-datacircle/", env!("CARGO_PKG_VERSION"));

/// The longest a 429 is waited for, and the wait when its Retry-After says none.
const LONGEST_WAIT: u64 = 60;

/// A client of Datacircle's open API, making its four calls. No key.
///
/// It is cheap to clone: clones share one connection pool. Attach [`Datacircle::fairing()`] to manage one, or manage your
/// own, and take it in a handler as a request guard, `async fn handler(datacircle: Datacircle)`, or as
/// `&State<Datacircle>`.
#[derive(Clone, Debug)]
pub struct Datacircle {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    base: Url,
    http: reqwest::Client,
    timeout: Option<Duration>,
}

impl Default for Datacircle {
    fn default() -> Self {
        Self::new()
    }
}

impl Datacircle {
    /// A client calling [`BASE_URL`] with a reqwest client of its own and no timeout.
    pub fn new() -> Self {
        Self::builder().build()
    }

    /// A client to set up: another address, your own reqwest client, a timeout.
    pub fn builder() -> Builder {
        Builder::default()
    }

    /// `GET /apis`: every API on the sheet, in its order, with its slug, its counts and its best plan.
    pub async fn list_apis(&self) -> Result<Vec<Api>, Error> {
        self.decode(&["apis"], Vec::new()).await
    }

    /// `GET /apis/{slug}/best`: an API's plans, best first by score, each with its rank. `limit` is how many, 1 to
    /// 50: 10 when `None`.
    pub async fn best_plans(&self, slug: &str, limit: Option<u32>) -> Result<BestPlans, Error> {
        let mut query = Vec::new();
        if let Some(limit) = limit {
            query.push(("limit", limit.to_string()));
        }
        self.decode(&["apis", slug, "best"], query).await
    }

    /// `GET /plans`: every plan, or an API's, or those whose provider or plan name holds every word of a query.
    pub async fn search_plans(&self, search: &Search) -> Result<PlanSearch, Error> {
        self.decode(&["plans"], search.query_pairs()).await
    }

    /// `GET /providers/{slug}`: one provider on each API it sells, with its rank there. Its slug is its name in
    /// lowercase letters and digits, the rest a hyphen, as Bright Data's `bright-data`.
    pub async fn provider(&self, slug: &str, plans: ProviderPlans) -> Result<Provider, Error> {
        let mut query = Vec::new();
        if plans != ProviderPlans::All {
            query.push(("plans", plans.as_str().to_owned()));
        }
        self.decode(&["providers", slug], query).await
    }

    /// `GET` of a path of the API, as `/apis` or `/apis/email-finder/best`, with its query, and its JSON as it came.
    /// Its errors are those of the other methods.
    pub async fn raw(&self, path: &str, query: &[(&str, &str)]) -> Result<Bytes, Error> {
        let base = self.inner.base.as_str().trim_end_matches('/');
        let mut url = Url::parse(&format!("{base}/{}", path.trim_start_matches('/')))
            .map_err(|error| Error::bad_gateway(format!("datacircle: {error}: {path}"), None))?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        self.get(url).await
    }

    /// The call of these path segments, each escaped, with its query, and its JSON as it came.
    pub(crate) async fn call<K: AsRef<str>, V: AsRef<str>>(
        &self,
        segments: &[&str],
        query: &[(K, V)],
    ) -> Result<Bytes, Error> {
        let mut url = self.inner.base.clone();
        url.path_segments_mut()
            .map_err(|()| Error::bad_gateway(format!("datacircle: {} takes no path", self.inner.base), None))?
            .pop_if_empty()
            .extend(segments);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        self.get(url).await
    }

    async fn decode<T: DeserializeOwned>(&self, segments: &[&str], query: Vec<(&str, String)>) -> Result<T, Error> {
        let body = self.call(segments, &query).await?;
        serde_json::from_slice(&body).map_err(|error| Error::bad_gateway(format!("datacircle: {error}"), Some(200)))
    }

    /// One GET, bounded by the timeout, a 429's wait included.
    async fn get(&self, url: Url) -> Result<Bytes, Error> {
        match self.inner.timeout {
            Some(timeout) => tokio::time::timeout(timeout, self.fetch(url))
                .await
                .unwrap_or_else(|_| Err(Error::timeout(timeout))),
            None => self.fetch(url).await,
        }
    }

    /// One GET and its JSON as it came. A 429 is waited for once, as its Retry-After says, a minute at most.
    async fn fetch(&self, url: Url) -> Result<Bytes, Error> {
        let mut waited = false;
        loop {
            let response = self
                .inner
                .http
                .get(url.clone())
                .header(ACCEPT, "application/json")
                .header(USER_AGENT, AGENT)
                .send()
                .await
                .map_err(Error::unreachable)?;
            let status = response.status();
            let retry_after = response
                .headers()
                .get(RETRY_AFTER)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            if status == StatusCode::TOO_MANY_REQUESTS && !waited {
                waited = true;
                tokio::time::sleep(wait(retry_after.as_deref())).await;
                continue;
            }
            let body = response.bytes().await.map_err(Error::unreachable)?;
            if status.is_client_error() {
                return Err(Error::refused(status, body, retry_after));
            }
            if status != StatusCode::OK || serde_json::from_slice::<IgnoredAny>(&body).is_err() {
                let reason = status.canonical_reason().unwrap_or("");
                return Err(Error::bad_gateway(
                    format!("datacircle: the API answered {} {reason}", status.as_u16())
                        .trim_end()
                        .to_owned(),
                    Some(status.as_u16()),
                ));
            }
            return Ok(body);
        }
    }
}

fn wait(retry_after: Option<&str>) -> Duration {
    let seconds = retry_after
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|seconds| (1..=LONGEST_WAIT).contains(seconds))
        .unwrap_or(LONGEST_WAIT);
    Duration::from_secs(seconds)
}

/// Sets up a [`Datacircle`] client.
#[derive(Debug, Default)]
pub struct Builder {
    base: Option<Url>,
    http: Option<reqwest::Client>,
    timeout: Option<Duration>,
}

impl Builder {
    /// The API's address, [`BASE_URL`] when not set.
    pub fn base_url(mut self, base: Url) -> Self {
        self.base = Some(base);
        self
    }

    /// The reqwest client that makes the calls, one of its own when not set. It asks for gzip and unpacks the
    /// answers unless it was built with `no_gzip()`.
    pub fn http_client(mut self, http: reqwest::Client) -> Self {
        self.http = Some(http);
        self
    }

    /// Bounds each call, a 429's wait included: past it the call fails with a 504 [`Error`]. None when not set.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// The client.
    pub fn build(self) -> Datacircle {
        Datacircle {
            inner: Arc::new(Inner {
                base: self
                    .base
                    .unwrap_or_else(|| Url::parse(BASE_URL).expect("BASE_URL is a URL")),
                http: self.http.unwrap_or_default(),
                timeout: self.timeout,
            }),
        }
    }
}
