//! Linear, read-only: issues assigned to the person (GraphQL, personal API key).
//! Endpoint, header and pagination as documented.

use anyhow::{Context as _, Result};
use serde_json::{Value, json};

use super::{Issue, Provider, Transport, http_error};
use koon_engine::store::TaskStatus;

pub const ENDPOINT: &str = "https://api.linear.app/graphql";
const MAX_PAGES: usize = 10;

const QUERY: &str = "query Assigned($after: String, $filter: IssueFilter) {
  viewer {
    assignedIssues(first: 50, after: $after, filter: $filter, orderBy: updatedAt) {
      nodes { identifier title url priorityLabel updatedAt state { name type } team { key } inverseRelations { nodes { type issue { identifier } } } }
      pageInfo { hasNextPage endCursor }
    }
  }
}";

/// The request body for one page. Only open work: workflow types, not status names,
/// which differ per team.
pub fn request_body(team: Option<&str>, after: Option<&str>) -> String {
    let mut filter =
        json!({ "state": { "type": { "in": ["triage", "backlog", "unstarted", "started"] } } });
    if let (Some(team), Some(map)) = (team, filter.as_object_mut()) {
        map.insert("team".into(), json!({ "key": { "eq": team } }));
    }
    let body = json!({ "query": QUERY, "variables": { "after": after, "filter": filter } });
    body.to_string()
}

fn category(state_type: &str) -> TaskStatus {
    match state_type {
        "started" => TaskStatus::InProgress,
        "completed" | "canceled" => TaskStatus::Done,
        _ => TaskStatus::Todo,
    }
}

/// One page: the issues and the cursor of the next page (if any).
pub fn parse_page(body: &str) -> Result<(Vec<Issue>, Option<String>)> {
    let value: Value =
        serde_json::from_str(body).context("Linear sent something that is not JSON")?;
    if let Some(message) = value.pointer("/errors/0/message").and_then(Value::as_str) {
        anyhow::bail!("Linear: {message}");
    }
    let connection = value
        .pointer("/data/viewer/assignedIssues")
        .context("Linear answer has no assignedIssues")?;
    let text = |node: &Value, path: &str| {
        node.pointer(path)
            .and_then(Value::as_str)
            .map(str::to_string)
    };
    let issues = connection
        .get("nodes")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter_map(|node| {
            Some(Issue {
                provider: Provider::Linear,
                key: text(node, "/identifier")?,
                title: text(node, "/title").unwrap_or_default(),
                status: text(node, "/state/name").unwrap_or_default(),
                category: category(&text(node, "/state/type").unwrap_or_default()),
                priority: text(node, "/priorityLabel").filter(|p| p != "No priority"),
                url: text(node, "/url"),
                updated_at: text(node, "/updatedAt"),
                // `X blocks this issue` is one of this issue's inverse relations.
                blocked_by: node
                    .pointer("/inverseRelations/nodes")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter(|r| r.get("type").and_then(Value::as_str) == Some("blocks"))
                    .filter_map(|r| text(r, "/issue/identifier"))
                    .collect(),
            })
        })
        .collect();
    let has_next = connection
        .pointer("/pageInfo/hasNextPage")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let cursor = connection
        .pointer("/pageInfo/endCursor")
        .and_then(Value::as_str)
        .map(str::to_string);
    Ok((issues, if has_next { cursor } else { None }))
}

/// All open issues assigned to the token's owner, optionally in one team.
pub fn list_assigned(
    transport: &impl Transport,
    token: &str,
    team: Option<&str>,
) -> Result<Vec<Issue>> {
    let headers = [
        ("Content-Type", "application/json"),
        ("Authorization", token),
    ];
    let mut issues = Vec::new();
    let mut after: Option<String> = None;
    for _ in 0..MAX_PAGES {
        let response = transport.post(ENDPOINT, &headers, &request_body(team, after.as_deref()))?;
        if response.status != 200 {
            return Err(http_error(Provider::Linear, &response));
        }
        let (page, next) = parse_page(&response.body)?;
        issues.extend(page);
        let exhausted = response
            .header("X-RateLimit-Requests-Remaining")
            .is_some_and(|r| r.trim() == "0");
        match next {
            Some(cursor) if !exhausted => after = Some(cursor),
            _ => break,
        }
    }
    Ok(issues)
}
