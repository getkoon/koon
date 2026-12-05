//! Linear and Jira adapters against recorded responses — no network.

use std::cell::RefCell;

use anyhow::Result;
use koon::store::TaskStatus;
use koon::trackers::{HttpResponse, Transport, jira, linear};

/// A recorded request: URL, headers, body.
type Request = (String, Vec<(String, String)>, String);

/// Answers each POST with the next recorded response and remembers the requests.
struct Recorded {
    answers: RefCell<Vec<HttpResponse>>,
    requests: RefCell<Vec<Request>>,
}

impl Recorded {
    fn new(answers: Vec<HttpResponse>) -> Self {
        Self {
            answers: RefCell::new(answers.into_iter().rev().collect()),
            requests: RefCell::new(Vec::new()),
        }
    }
}

impl Transport for Recorded {
    fn post(&self, url: &str, headers: &[(&str, &str)], body: &str) -> Result<HttpResponse> {
        let headers = headers
            .iter()
            .map(|(k, v)| ((*k).to_string(), (*v).to_string()))
            .collect();
        self.requests
            .borrow_mut()
            .push((url.to_string(), headers, body.to_string()));
        self.answers
            .borrow_mut()
            .pop()
            .ok_or_else(|| anyhow::anyhow!("no more recorded answers"))
    }
}

fn ok(body: &str) -> HttpResponse {
    HttpResponse {
        status: 200,
        headers: vec![("X-RateLimit-Requests-Remaining".into(), "1499".into())],
        body: body.into(),
    }
}

const LINEAR_PAGE_1: &str = r#"{"data":{"viewer":{"assignedIssues":{"nodes":[
 {"identifier":"ORB-142","title":"JDBC metadata extraction","url":"https://linear.app/acme/issue/ORB-142","priorityLabel":"High","updatedAt":"2026-12-01T10:00:00.000Z","state":{"name":"In Progress","type":"started"},"team":{"key":"ORB"}}
],"pageInfo":{"hasNextPage":true,"endCursor":"c1"}}}}}"#;
const LINEAR_PAGE_2: &str = r#"{"data":{"viewer":{"assignedIssues":{"nodes":[
 {"identifier":"ORB-170","title":"Retry policy","url":"https://linear.app/acme/issue/ORB-170","priorityLabel":"No priority","updatedAt":"2026-11-30T10:00:00.000Z","state":{"name":"Todo","type":"unstarted"},"team":{"key":"ORB"}}
],"pageInfo":{"hasNextPage":false,"endCursor":"c2"}}}}}"#;

#[test]
fn linear_follows_page_info_and_sends_the_key_without_bearer() -> Result<()> {
    let transport = Recorded::new(vec![ok(LINEAR_PAGE_1), ok(LINEAR_PAGE_2)]);
    let issues = linear::list_assigned(&transport, "lin_api_secret", Some("ORB"))?;
    assert_eq!(
        issues.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
        ["ORB-142", "ORB-170"]
    );
    assert_eq!(issues[0].category, TaskStatus::InProgress);
    assert_eq!(issues[0].priority.as_deref(), Some("High"));
    assert_eq!(issues[1].priority, None, "'No priority' is not shown");
    let requests = transport.requests.borrow();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].0, "https://api.linear.app/graphql");
    assert!(
        requests[0]
            .1
            .contains(&("Authorization".into(), "lin_api_secret".into())),
        "no Bearer prefix"
    );
    let second: serde_json::Value = serde_json::from_str(&requests[1].2)?;
    assert_eq!(second["variables"]["after"], "c1");
    assert_eq!(second["variables"]["filter"]["team"]["key"]["eq"], "ORB");
    Ok(())
}

#[test]
fn linear_stops_when_the_rate_limit_is_exhausted_and_reports_errors() -> Result<()> {
    let mut exhausted = ok(LINEAR_PAGE_1);
    exhausted.headers = vec![("X-RateLimit-Requests-Remaining".into(), "0".into())];
    let transport = Recorded::new(vec![exhausted, ok(LINEAR_PAGE_2)]);
    assert_eq!(linear::list_assigned(&transport, "k", None)?.len(), 1);

    let refused = Recorded::new(vec![HttpResponse {
        status: 401,
        headers: vec![],
        body: String::new(),
    }]);
    let err = linear::list_assigned(&refused, "bad", None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(
        err.contains("refused the token") && !err.contains("bad"),
        "{err}"
    );

    let graphql = Recorded::new(vec![ok(
        r#"{"errors":[{"message":"Field 'x' is invalid"}]}"#,
    )]);
    let err = linear::list_assigned(&graphql, "k", None)
        .err()
        .map(|e| e.to_string())
        .unwrap_or_default();
    assert!(err.contains("Field 'x' is invalid"), "{err}");
    Ok(())
}

const JIRA_PAGE_1: &str = r#"{"issues":[
 {"id":"10482","key":"DATA-871","fields":{"summary":"Snowflake lineage parser","status":{"name":"In Progress","statusCategory":{"key":"indeterminate"}},"priority":{"name":"Medium"},"updated":"2026-12-01T09:00:00.000+0100"}}
],"nextPageToken":"tok-2","isLast":false}"#;
const JIRA_PAGE_2: &str = r#"{"issues":[
 {"id":"10490","key":"DATA-880","fields":{"summary":"Document the API","status":{"name":"To Do","statusCategory":{"key":"new"}},"priority":null,"updated":"2026-11-28T09:00:00.000+0100"}}
],"isLast":true}"#;

#[test]
fn jira_uses_bounded_jql_basic_auth_and_next_page_token() -> Result<()> {
    let transport = Recorded::new(vec![ok(JIRA_PAGE_1), ok(JIRA_PAGE_2)]);
    let issues = jira::list_assigned(
        &transport,
        "https://acme.atlassian.net/",
        "me@acme.io",
        "tok",
        Some("DATA"),
    )?;
    assert_eq!(
        issues.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
        ["DATA-871", "DATA-880"]
    );
    assert_eq!(issues[0].category, TaskStatus::InProgress);
    assert_eq!(issues[1].category, TaskStatus::Todo);
    assert_eq!(
        issues[0].url.as_deref(),
        Some("https://acme.atlassian.net/browse/DATA-871")
    );
    let requests = transport.requests.borrow();
    assert_eq!(
        requests[0].0,
        "https://acme.atlassian.net/rest/api/3/search/jql"
    );
    let auth = requests[0]
        .1
        .iter()
        .find(|(k, _)| k == "Authorization")
        .map(|(_, v)| v.clone())
        .unwrap_or_default();
    assert_eq!(
        auth, "Basic bWVAYWNtZS5pbzp0b2s=",
        "base64 of me@acme.io:tok"
    );
    let first: serde_json::Value = serde_json::from_str(&requests[0].2)?;
    assert_eq!(
        first["jql"],
        "assignee = currentUser() AND statusCategory != Done AND project = \"DATA\" ORDER BY updated DESC"
    );
    assert_eq!(
        first["fields"],
        serde_json::json!(["summary", "status", "priority", "updated", "issuelinks"])
    );
    let second: serde_json::Value = serde_json::from_str(&requests[1].2)?;
    assert_eq!(second["nextPageToken"], "tok-2");
    Ok(())
}

#[test]
fn tracker_blocks_links_are_read_as_blockers() -> Result<()> {
    let jira = r#"{"issues":[{"key":"DATA-9","fields":{"summary":"s","status":{"name":"To Do","statusCategory":{"key":"new"}},
      "issuelinks":[
        {"type":{"name":"Blocks","inward":"is blocked by","outward":"blocks"},"inwardIssue":{"key":"DATA-1"}},
        {"type":{"name":"Blocks","inward":"is blocked by","outward":"blocks"},"outwardIssue":{"key":"DATA-2"}},
        {"type":{"name":"Relates"},"inwardIssue":{"key":"DATA-3"}}]}}],"isLast":true}"#;
    let (issues, _) = jira::parse_page(jira, "acme.atlassian.net")?;
    assert_eq!(
        issues[0].blocked_by,
        ["DATA-1"],
        "only what blocks it, not what it blocks"
    );
    let linear = r#"{"data":{"viewer":{"assignedIssues":{"nodes":[{"identifier":"ENG-5","title":"t","state":{"name":"Todo","type":"unstarted"},
      "inverseRelations":{"nodes":[{"type":"blocks","issue":{"identifier":"ENG-1"}},{"type":"related","issue":{"identifier":"ENG-2"}}]}}],
      "pageInfo":{"hasNextPage":false}}}}}"#;
    let (issues, _) = linear::parse_page(linear)?;
    assert_eq!(issues[0].blocked_by, ["ENG-1"]);
    Ok(())
}
