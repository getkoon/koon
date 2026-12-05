//! Jira Cloud, read-only: `POST /rest/api/3/search/jql` with a bounded JQL,
//! basic auth (e-mail + API token), `nextPageToken` pagination.

use anyhow::{Context as _, Result};
use base64::prelude::{BASE64_STANDARD, Engine as _};
use serde_json::{Value, json};

use super::{Issue, Provider, Transport, http_error};
use koon_engine::store::TaskStatus;

const MAX_PAGES: usize = 10;

/// `https://acme.atlassian.net/` → `acme.atlassian.net`.
pub fn normalize_site(site: &str) -> String {
    let site = site.trim();
    let site = site
        .strip_prefix("https://")
        .or_else(|| site.strip_prefix("http://"))
        .unwrap_or(site);
    // A pasted page of the site (a board, an issue) gives its host.
    site.split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_string()
}

/// Bounded JQL: always `assignee = currentUser()`, open work only, newest first.
pub fn jql(project: Option<&str>) -> String {
    let project = project.map_or_else(String::new, |p| {
        format!(" AND project = \"{}\"", p.replace('"', ""))
    });
    format!("assignee = currentUser() AND statusCategory != Done{project} ORDER BY updated DESC")
}

pub fn request_body(project: Option<&str>, next: Option<&str>) -> String {
    json!({
        "jql": jql(project),
        "fields": ["summary", "status", "priority", "updated", "issuelinks"],
        "maxResults": 50,
        "nextPageToken": next,
    })
    .to_string()
}

fn category(key: &str) -> TaskStatus {
    match key {
        "indeterminate" => TaskStatus::InProgress,
        "done" => TaskStatus::Done,
        _ => TaskStatus::Todo,
    }
}

/// One page: issues and the token of the next page, `None` when `isLast`.
pub fn parse_page(body: &str, site: &str) -> Result<(Vec<Issue>, Option<String>)> {
    let value: Value =
        serde_json::from_str(body).context("Jira sent something that is not JSON")?;
    let text = |node: &Value, path: &str| {
        node.pointer(path)
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let issues = value
        .get("issues")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|issue| {
            let key = text(issue, "/key")?;
            Some(Issue {
                provider: Provider::Jira,
                url: Some(format!("https://{site}/browse/{key}")),
                title: text(issue, "/fields/summary").unwrap_or_default(),
                status: text(issue, "/fields/status/name").unwrap_or_default(),
                category: category(
                    &text(issue, "/fields/status/statusCategory/key").unwrap_or_default(),
                ),
                priority: text(issue, "/fields/priority/name"),
                updated_at: text(issue, "/fields/updated"),
                // A `Blocks` link holding an inward issue reads "this is blocked by it".
                blocked_by: issue
                    .pointer("/fields/issuelinks")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter(|l| text(l, "/type/name").as_deref() == Some("Blocks"))
                    .filter_map(|l| text(l, "/inwardIssue/key"))
                    .collect(),
                key,
            })
        })
        .collect();
    let is_last = value.get("isLast").and_then(Value::as_bool).unwrap_or(true);
    let next = value
        .get("nextPageToken")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok((issues, if is_last { None } else { next }))
}

pub fn list_assigned(
    transport: &impl Transport,
    site: &str,
    email: &str,
    token: &str,
    project: Option<&str>,
) -> Result<Vec<Issue>> {
    let site = normalize_site(site);
    let url = format!("https://{site}/rest/api/3/search/jql");
    let auth = format!(
        "Basic {}",
        BASE64_STANDARD.encode(format!("{email}:{token}"))
    );
    let headers = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
        ("Authorization", auth.as_str()),
    ];
    let mut issues = Vec::new();
    let mut next: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let response = transport.post(&url, &headers, &request_body(project, next.as_deref()))?;
        if response.status != 200 {
            return Err(http_error(Provider::Jira, &response));
        }
        let (page, token) = parse_page(&response.body, &site)?;
        issues.extend(page);
        match token {
            Some(t) => next = Some(t),
            None => break,
        }
    }
    Ok(issues)
}
