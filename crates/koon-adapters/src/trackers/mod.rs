//! Read-only issue trackers (Linear, Jira). Nothing is ever written to a tracker.
//! HTTP goes through `Transport`, so adapters are tested against recorded responses.

pub mod guide;
pub mod jira;
pub mod linear;
pub mod secrets;
pub mod sync;

use std::time::Duration;

use anyhow::{Context as _, Result};
use serde::Serialize;

use koon_engine::store::TaskStatus;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Linear,
    Jira,
}

impl Provider {
    pub const ALL: [Self; 2] = [Self::Linear, Self::Jira];

    pub fn id(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Jira => "jira",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Jira => "Jira",
        }
    }

    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }
}

/// Display name of a task source: `linear` → Linear, `backlog` → Backlog.md, `local` → Local.
pub fn source_label(id: &str) -> String {
    match id {
        crate::backlog::PROVIDER => "Backlog.md".to_string(),
        "local" => "Local".to_string(),
        other => Provider::parse(other).map_or_else(|| other.to_string(), |p| p.name().to_string()),
    }
}

/// An issue assigned to the person, as read from a tracker.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Issue {
    pub provider: Provider,
    pub key: String,
    pub title: String,
    pub status: String,
    pub category: TaskStatus,
    pub priority: Option<String>,
    pub url: Option<String>,
    pub updated_at: Option<String>,
    /// Keys of the issues that block this one (the tracker's own links).
    pub blocked_by: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

impl HttpResponse {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// A POST with headers; real HTTP in the app, recorded answers in tests.
pub trait Transport {
    fn post(&self, url: &str, headers: &[(&str, &str)], body: &str) -> Result<HttpResponse>;

    /// A GET (Jira's transitions); transports that only post refuse it.
    fn get(&self, url: &str, _headers: &[(&str, &str)]) -> Result<HttpResponse> {
        anyhow::bail!("this transport cannot GET {url}")
    }
}

/// Real HTTP through ureq, with a global timeout so a sync never hangs.
pub struct Http {
    agent: ureq::Agent,
}

impl Http {
    pub fn new() -> Self {
        let agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(20)))
            .build()
            .into();
        Self { agent }
    }
}

impl Default for Http {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for Http {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<HttpResponse> {
        let request = headers
            .iter()
            .fold(self.agent.get(url), |req, (k, v)| req.header(*k, *v));
        let response = request
            .call()
            .with_context(|| format!("cannot reach {url}"))?;
        answer(response)
    }

    fn post(&self, url: &str, headers: &[(&str, &str)], body: &str) -> Result<HttpResponse> {
        let request = headers
            .iter()
            .fold(self.agent.post(url), |req, (k, v)| req.header(*k, *v));
        let response = request
            .send(body)
            .with_context(|| format!("cannot reach {url}"))?;
        answer(response)
    }
}

/// An HTTP answer read whole: status, headers, body.
fn answer(mut response: ureq::http::Response<ureq::Body>) -> Result<HttpResponse> {
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_str().unwrap_or_default().to_string()))
        .collect();
    let body = response
        .body_mut()
        .read_to_string()
        .context("cannot read the answer")?;
    Ok(HttpResponse {
        status,
        headers,
        body,
    })
}

/// A clear message for an HTTP failure; never includes the token.
pub fn http_error(provider: Provider, response: &HttpResponse) -> anyhow::Error {
    let name = provider.name();
    match response.status {
        401 | 403 => anyhow::anyhow!(
            "{name} refused the token ({}). Reconnect it: koon tracker connect {}",
            response.status,
            provider.id()
        ),
        404 => anyhow::anyhow!("{name} endpoint not found (404): check the site address"),
        429 => anyhow::anyhow!("{name} rate limit reached (429): try again later"),
        code => anyhow::anyhow!("{name} answered {code}"),
    }
}
