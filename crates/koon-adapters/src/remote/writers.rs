//! The writers behind an approved plan: Linear and Jira through their APIs, Backlog.md
//! through its CLI, GitHub through gh. Each answers with an Outcome; a request that got
//! no answer is Unknown, never assumed done.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{Change, Outcome, Writer};
use crate::settings::Settings;
use crate::trackers::{Provider, Transport};

/// The writer koon uses: every service a plan can name.
pub struct Services<'a, T: Transport> {
    pub transport: &'a T,
    pub settings: &'a Settings,
    pub root: PathBuf,
}

impl<T: Transport> Writer for Services<'_, T> {
    fn write(&self, change: &Change) -> Outcome {
        match change {
            Change::Status {
                provider,
                key,
                after,
                ..
            } => self.tracker(provider, &Edit::Status { key, after }),
            Change::Comment {
                provider,
                key,
                text,
            } => self.tracker(provider, &Edit::Comment { key, text }),
            Change::PullRequest {
                title,
                body,
                base,
                head,
            } => github(&self.root, [title, body, base, head]),
            Change::File { path, content } => file(&self.root, path, content),
            Change::Link { path, target } => {
                crate::capabilities::expose::write(&self.root, path, target)
            }
            Change::BacklogDecision {
                title,
                context,
                decision,
                consequences,
                alternatives,
            } => backlog_decision(
                &self.root,
                [title, context, decision, consequences, alternatives],
            ),
        }
    }
}

/// What a tracker is asked to change on one of its issues.
#[derive(Clone, Copy, Debug)]
pub enum Edit<'a> {
    Status { key: &'a str, after: &'a str },
    Comment { key: &'a str, text: &'a str },
}

impl<T: Transport> Services<'_, T> {
    /// A tracker edit, sent to the tracker that owns the issue.
    fn tracker(&self, provider: &str, edit: &Edit<'_>) -> Outcome {
        match provider {
            "Linear" => self.with_token(Provider::Linear, "", |token| {
                linear(self.transport, token, edit)
            }),
            "Jira" => match (&self.settings.jira_site, &self.settings.jira_email) {
                (Some(site), Some(email)) => {
                    let detail = crate::trackers::sync::jira_detail(site, email);
                    let site = crate::trackers::jira::normalize_site(site);
                    self.with_token(Provider::Jira, &detail, |token| {
                        jira(self.transport, &site, &basic(email, token), edit)
                    })
                }
                _ => Outcome::Failed("Jira is not connected: koon tracker connect jira".into()),
            },
            crate::backlog::PROVIDER_NAME => backlog(&self.root, edit),
            other => Outcome::Failed(format!("koon cannot write to {other}")),
        }
    }
}

impl<T: Transport> Services<'_, T> {
    fn with_token(
        &self,
        provider: Provider,
        detail: &str,
        f: impl FnOnce(&str) -> Outcome,
    ) -> Outcome {
        match crate::trackers::secrets::get(provider, detail) {
            Ok(Some(token)) => f(&token),
            Ok(None) => Outcome::Failed(format!(
                "no {} token: connect it with koon tracker connect {}",
                provider.name(),
                provider.id()
            )),
            Err(err) => Outcome::Failed(format!("{err:#}")),
        }
    }
}

fn basic(email: &str, token: &str) -> String {
    use base64::Engine as _;
    let encoded = base64::engine::general_purpose::STANDARD.encode(format!("{email}:{token}"));
    format!("Basic {encoded}")
}

/// A request that went out: 2xx done, any other status refused, no answer unknown.
fn outcome(
    answer: anyhow::Result<crate::trackers::HttpResponse>,
    what: &str,
) -> Result<Value, Outcome> {
    match answer {
        Err(err) => Err(Outcome::Unknown(format!("{what}: {err:#}"))),
        Ok(r) if (200..300).contains(&r.status) => {
            Ok(serde_json::from_str(&r.body).unwrap_or(Value::Null))
        }
        Ok(r) => Err(Outcome::Failed(format!("{what}: HTTP {}", r.status))),
    }
}

const LINEAR: &str = "https://api.linear.app/graphql";

/// Linear: a state by its name (the issue's team decides the ids), or a comment.
pub fn linear(transport: &impl Transport, token: &str, edit: &Edit<'_>) -> Outcome {
    let headers = [
        ("Content-Type", "application/json"),
        ("Authorization", token),
    ];
    let post = |query: &str, variables: Value| {
        let body = json!({ "query": query, "variables": variables }).to_string();
        transport.post(LINEAR, &headers, &body)
    };
    let issue = |key: &str| -> Result<Value, Outcome> {
        let q =
            "query($id: String!) { issue(id: $id) { id team { states { nodes { id name } } } } }";
        let answer = outcome(post(q, json!({ "id": key })), "Linear issue")?;
        answer
            .pointer("/data/issue")
            .cloned()
            .filter(|v| !v.is_null())
            .ok_or_else(|| Outcome::Failed(format!("Linear has no issue {key}")))
    };
    let done = |answer: Result<Value, Outcome>, path: &str| match answer {
        Ok(v) if v.pointer(path).and_then(Value::as_bool) == Some(true) => Outcome::Confirmed,
        Ok(_) => Outcome::Failed("Linear refused the change".into()),
        Err(o) => o,
    };
    match *edit {
        Edit::Status { key, after } => {
            let issue = match issue(key) {
                Ok(i) => i,
                Err(o) => return o,
            };
            let state = issue
                .pointer("/team/states/nodes")
                .and_then(Value::as_array)
                .and_then(|s| {
                    s.iter().find(|n| {
                        n["name"]
                            .as_str()
                            .is_some_and(|x| x.eq_ignore_ascii_case(after))
                    })
                })
                .and_then(|n| n["id"].as_str());
            let Some(state) = state else {
                return Outcome::Failed(format!("Linear has no state named {after} for {key}"));
            };
            let m = "mutation($id: String!, $state: String!) { issueUpdate(id: $id, input: { stateId: $state }) { success } }";
            let id = issue["id"].as_str().unwrap_or_default();
            done(
                outcome(
                    post(m, json!({ "id": id, "state": state })),
                    "Linear update",
                ),
                "/data/issueUpdate/success",
            )
        }
        Edit::Comment { key, text } => {
            let issue = match issue(key) {
                Ok(i) => i,
                Err(o) => return o,
            };
            let m = "mutation($id: String!, $body: String!) { commentCreate(input: { issueId: $id, body: $body }) { success } }";
            let id = issue["id"].as_str().unwrap_or_default();
            done(
                outcome(post(m, json!({ "id": id, "body": text })), "Linear comment"),
                "/data/commentCreate/success",
            )
        }
    }
}

/// Jira: the transition that leads to the status asked, or a comment (Atlassian document).
pub fn jira(transport: &impl Transport, site: &str, auth: &str, edit: &Edit<'_>) -> Outcome {
    let headers = [
        ("Content-Type", "application/json"),
        ("Accept", "application/json"),
        ("Authorization", auth),
    ];
    match *edit {
        Edit::Status { key, after } => {
            let url = format!("https://{site}/rest/api/3/issue/{key}/transitions");
            let list = match outcome(transport.get(&url, &headers), "Jira transitions") {
                Ok(v) => v,
                Err(o) => return o,
            };
            let wanted = |t: &&Value| {
                let named = |p: &str| {
                    t.pointer(p)
                        .and_then(Value::as_str)
                        .is_some_and(|n| n.eq_ignore_ascii_case(after))
                };
                named("/to/name") || named("/name")
            };
            let id = list["transitions"]
                .as_array()
                .and_then(|ts| ts.iter().find(wanted))
                .and_then(|t| t["id"].as_str());
            let Some(id) = id else {
                return Outcome::Failed(format!("Jira offers no transition to {after} for {key}"));
            };
            let body = json!({ "transition": { "id": id } }).to_string();
            outcome(transport.post(&url, &headers, &body), "Jira transition")
                .map_or_else(|o| o, |_| Outcome::Confirmed)
        }
        Edit::Comment { key, text } => {
            let url = format!("https://{site}/rest/api/3/issue/{key}/comment");
            let paragraphs: Vec<Value> = text
                .split("\n\n")
                .map(|p| json!({ "type": "paragraph", "content": [{ "type": "text", "text": p }] }))
                .collect();
            let body = json!({ "body": { "type": "doc", "version": 1, "content": paragraphs } })
                .to_string();
            outcome(transport.post(&url, &headers, &body), "Jira comment")
                .map_or_else(|o| o, |_| Outcome::Confirmed)
        }
    }
}

/// Backlog.md: its own CLI changes the task file (as Backlog.md asks).
fn backlog(root: &Path, edit: &Edit<'_>) -> Outcome {
    let done = match *edit {
        Edit::Status { key, after } => crate::backlog::set_status(root, key, after),
        Edit::Comment { key, text } => crate::backlog::append_notes(root, key, text),
    };
    done.map_or_else(
        |err| Outcome::Failed(format!("{err:#}")),
        |()| Outcome::Confirmed,
    )
}

/// GitHub: `gh pr create`, the body on stdin.
fn github(root: &Path, [title, body, base, head]: [&String; 4]) -> Outcome {
    use std::io::Write as _;
    let child = std::process::Command::new("gh")
        .args([
            "pr",
            "create",
            "--base",
            base,
            "--head",
            head,
            "--title",
            title,
            "--body-file",
            "-",
        ])
        .current_dir(root)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(err) => return Outcome::Failed(format!("gh did not start: {err}")),
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _sent = stdin.write_all(body.as_bytes());
    }
    match child.wait_with_output() {
        Ok(o) if o.status.success() => Outcome::Confirmed,
        Ok(o) => Outcome::Failed(koon_engine::fit::line(
            &String::from_utf8_lossy(&o.stderr),
            200,
        )),
        Err(err) => Outcome::Unknown(format!("gh: {err}")),
    }
}

/// A new file in the repository; nothing already there is overwritten — a dangling link
/// included (the file is created atomically, never through a link). Never committed.
fn file(root: &Path, path: &str, content: &str) -> Outcome {
    use std::io::Write as _;
    let target = root.join(path);
    let created = target
        .parent()
        .map_or(Ok(()), std::fs::create_dir_all)
        .and_then(|()| {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&target)
        })
        .and_then(|mut f| f.write_all(content.as_bytes()));
    match created {
        Ok(()) => Outcome::Confirmed,
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
            Outcome::Failed(format!("{path} already exists: nothing was overwritten"))
        }
        Err(err) => Outcome::Failed(format!("{path}: {err}")),
    }
}

/// `backlog decision create` with its sections (Backlog.md keeps its own files).
fn backlog_decision(
    root: &Path,
    [title, context, decision, consequences, alternatives]: [&String; 5],
) -> Outcome {
    let done =
        crate::backlog::create_decision(root, title, context, decision, consequences, alternatives);
    done.map_or_else(
        |err| Outcome::Failed(format!("{err:#}")),
        |()| Outcome::Confirmed,
    )
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::{Edit, jira, linear};
    use crate::remote::Outcome;
    use crate::trackers::{HttpResponse, Transport};

    /// Answers each request in turn and keeps what it was sent.
    struct Recorded {
        answers: RefCell<Vec<anyhow::Result<HttpResponse>>>,
        sent: RefCell<Vec<(String, String)>>,
    }

    impl Recorded {
        fn new(answers: Vec<anyhow::Result<HttpResponse>>) -> Self {
            Self {
                answers: RefCell::new(answers.into_iter().rev().collect()),
                sent: RefCell::new(Vec::new()),
            }
        }

        fn next(&self, url: &str, body: &str) -> anyhow::Result<HttpResponse> {
            self.sent
                .borrow_mut()
                .push((url.to_string(), body.to_string()));
            self.answers
                .borrow_mut()
                .pop()
                .unwrap_or_else(|| Err(anyhow::anyhow!("no more answers")))
        }
    }

    impl Transport for Recorded {
        fn post(&self, url: &str, _: &[(&str, &str)], body: &str) -> anyhow::Result<HttpResponse> {
            self.next(url, body)
        }

        fn get(&self, url: &str, _: &[(&str, &str)]) -> anyhow::Result<HttpResponse> {
            self.next(url, "")
        }
    }

    fn ok(status: u16, body: &str) -> anyhow::Result<HttpResponse> {
        Ok(HttpResponse {
            status,
            headers: Vec::new(),
            body: body.into(),
        })
    }

    fn status(after: &str) -> Edit<'_> {
        Edit::Status {
            key: "ABC-142",
            after,
        }
    }

    #[test]
    fn a_new_file_is_written_once_and_never_overwritten() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        assert_eq!(
            super::file(dir.path(), "docs/adr/0001-x.md", "# 1. X\n"),
            Outcome::Confirmed
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("docs/adr/0001-x.md"))?,
            "# 1. X\n"
        );
        assert!(
            matches!(super::file(dir.path(), "docs/adr/0001-x.md", "other"), Outcome::Failed(m) if m.contains("already exists"))
        );
        // A dangling link is never written through.
        std::os::unix::fs::symlink(
            dir.path().join("elsewhere.md"),
            dir.path().join("docs/adr/0002-y.md"),
        )?;
        assert!(matches!(
            super::file(dir.path(), "docs/adr/0002-y.md", "z"),
            Outcome::Failed(_)
        ));
        assert!(
            !dir.path().join("elsewhere.md").exists(),
            "nothing written through the link"
        );
        assert_eq!(
            std::fs::read_to_string(dir.path().join("docs/adr/0001-x.md"))?,
            "# 1. X\n"
        );
        Ok(())
    }

    #[test]
    fn jira_moves_through_the_transition_named_like_the_status() {
        let t = Recorded::new(vec![
            ok(
                200,
                r#"{"transitions":[{"id":"21","name":"Start","to":{"name":"In Progress"}},{"id":"31","name":"Finish","to":{"name":"Done"}}]}"#,
            ),
            ok(204, ""),
        ]);
        assert_eq!(
            jira(&t, "acme.atlassian.net", "Basic x", &status("Done")),
            Outcome::Confirmed
        );
        let sent = t.sent.borrow();
        assert_eq!(
            sent[1].0,
            "https://acme.atlassian.net/rest/api/3/issue/ABC-142/transitions"
        );
        assert!(sent[1].1.contains(r#""id":"31""#), "{}", sent[1].1);
    }

    #[test]
    fn a_refusal_fails_and_no_answer_is_unknown() {
        let refused = Recorded::new(vec![ok(403, "")]);
        assert!(
            matches!(jira(&refused, "s", "a", &status("Done")), Outcome::Failed(m) if m.contains("403"))
        );
        let dropped = Recorded::new(vec![
            ok(200, r#"{"transitions":[{"id":"31","to":{"name":"Done"}}]}"#),
            Err(anyhow::anyhow!("timed out")),
        ]);
        assert!(
            matches!(jira(&dropped, "s", "a", &status("Done")), Outcome::Unknown(m) if m.contains("timed out"))
        );
    }

    #[test]
    fn linear_finds_the_state_by_name_then_updates_and_comments() {
        let issue = r#"{"data":{"issue":{"id":"uuid-1","team":{"states":{"nodes":[{"id":"s-todo","name":"Todo"},{"id":"s-done","name":"Done"}]}}}}}"#;
        let t = Recorded::new(vec![
            ok(200, issue),
            ok(200, r#"{"data":{"issueUpdate":{"success":true}}}"#),
        ]);
        assert_eq!(linear(&t, "lin_x", &status("done")), Outcome::Confirmed);
        assert!(t.sent.borrow()[1].1.contains(r#""state":"s-done""#));
        let comment = Edit::Comment {
            key: "ORB-7",
            text: "Merged in #248",
        };
        let t = Recorded::new(vec![
            ok(200, issue),
            ok(200, r#"{"data":{"commentCreate":{"success":true}}}"#),
        ]);
        assert_eq!(linear(&t, "lin_x", &comment), Outcome::Confirmed);
        assert!(t.sent.borrow()[1].1.contains("Merged in #248"));
    }

    #[test]
    fn an_unknown_status_fails_before_anything_is_written() {
        let issue = r#"{"data":{"issue":{"id":"u","team":{"states":{"nodes":[{"id":"s","name":"Todo"}]}}}}}"#;
        let t = Recorded::new(vec![ok(200, issue)]);
        assert!(
            matches!(linear(&t, "x", &status("Shipped")), Outcome::Failed(m) if m.contains("no state named Shipped"))
        );
        assert_eq!(t.sent.borrow().len(), 1, "only the read");
    }
}
