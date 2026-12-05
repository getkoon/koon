//! Background sync: the UI shows the cache at once; a thread fetches and sends
//! results through a channel. A failing provider never blocks anything local.

use std::path::Path;
use std::sync::mpsc::{self, Receiver};

use anyhow::{Context as _, Result};

use super::{Http, Issue, Provider, Transport, jira, linear, secrets};
use crate::settings::Settings;
use koon_engine::store::FetchedIssue;

/// One connected tracker and the part of it this workspace looks at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    Linear {
        team: Option<String>,
    },
    Jira {
        site: String,
        email: String,
        project: Option<String>,
    },
}

impl Source {
    pub fn provider(&self) -> Provider {
        match self {
            Self::Linear { .. } => Provider::Linear,
            Self::Jira { .. } => Provider::Jira,
        }
    }

    /// The keychain detail for this source's token.
    pub fn secret_detail(&self) -> String {
        match self {
            Self::Linear { .. } => String::new(),
            Self::Jira { site, email, .. } => jira_detail(site, email),
        }
    }
}

pub fn jira_detail(site: &str, email: &str) -> String {
    format!("{}:{}", jira::normalize_site(site), email.trim())
}

/// A Linear team key seen in a branch name: `feat/ORB-142-x` → `ORB`. `T-<n>` is ours.
pub fn team_in_branch(branch: &str) -> Option<String> {
    branch
        .split(['/', '_'])
        .find_map(|part| {
            let (prefix, rest) = part.split_once('-')?;
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            let ok =
                prefix.len() >= 2 && prefix.chars().all(|c| c.is_ascii_alphabetic()) && digits > 0;
            ok.then(|| prefix.to_uppercase())
        })
        .filter(|team| team != "T")
}

/// The connected trackers, with this workspace's filters.
pub fn sources(settings: &Settings, root: &Path, branch: Option<&str>) -> Vec<Source> {
    let ws = settings.workspace(root);
    let mut list = Vec::new();
    if settings.linear {
        let team = ws.linear_team.or_else(|| branch.and_then(team_in_branch));
        list.push(Source::Linear { team });
    }
    if let (Some(site), Some(email)) = (&settings.jira_site, &settings.jira_email) {
        list.push(Source::Jira {
            site: site.clone(),
            email: email.clone(),
            project: ws.jira_project,
        });
    }
    list
}

/// Fetches one source with its token from the keychain.
pub fn fetch(source: &Source, transport: &impl Transport) -> Result<Vec<Issue>> {
    let provider = source.provider();
    let token = secrets::get(provider, &source.secret_detail())?.with_context(|| {
        format!(
            "no {} token: connect it with koon tracker connect {}",
            provider.name(),
            provider.id()
        )
    })?;
    match source {
        Source::Linear { team } => linear::list_assigned(transport, &token, team.as_deref()),
        Source::Jira {
            site,
            email,
            project,
        } => jira::list_assigned(transport, site, email, &token, project.as_deref()),
    }
}

#[derive(Debug)]
pub struct SyncResult {
    pub provider: Provider,
    pub result: Result<Vec<Issue>, String>,
}

/// Starts one background sync of every source; results arrive on the receiver.
pub fn spawn(sources: Vec<Source>) -> Receiver<SyncResult> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let http = Http::new();
        for source in sources {
            let result = fetch(&source, &http).map_err(|err| format!("{err:#}"));
            if tx
                .send(SyncResult {
                    provider: source.provider(),
                    result,
                })
                .is_err()
            {
                return;
            }
        }
    });
    rx
}

pub fn to_fetched(issue: &Issue) -> FetchedIssue {
    FetchedIssue {
        key: issue.key.clone(),
        title: issue.title.clone(),
        status: issue.status.clone(),
        category: issue.category,
        priority: issue.priority.clone(),
        url: issue.url.clone(),
        updated_at: issue.updated_at.clone(),
        blocked_by: issue.blocked_by.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Source, sources, team_in_branch};
    use crate::settings::{Settings, WorkspaceSettings};

    #[test]
    fn team_keys_come_from_branches_but_not_our_task_keys() {
        assert_eq!(team_in_branch("feat/ORB-142-jdbc").as_deref(), Some("ORB"));
        assert_eq!(team_in_branch("data-871-fix").as_deref(), Some("DATA"));
        assert_eq!(team_in_branch("feat/T-3-x"), None);
        assert_eq!(team_in_branch("main"), None);
    }

    #[test]
    fn only_connected_trackers_are_synced_with_workspace_filters() {
        let root = Path::new("/code/w");
        assert!(sources(&Settings::default(), root, None).is_empty());
        let settings = Settings {
            linear: true,
            jira_site: Some("acme.atlassian.net".into()),
            jira_email: Some("me@acme.io".into()),
            ..Settings::default()
        }
        .with_workspace(
            root,
            WorkspaceSettings {
                linear_team: None,
                jira_project: Some("DATA".into()),
            },
        );
        let list = sources(&settings, root, Some("feat/ORB-1-x"));
        assert_eq!(
            list,
            [
                Source::Linear {
                    team: Some("ORB".into())
                },
                Source::Jira {
                    site: "acme.atlassian.net".into(),
                    email: "me@acme.io".into(),
                    project: Some("DATA".into())
                },
            ]
        );
    }
}
