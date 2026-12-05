//! Pull requests and their review threads as koon keeps them: what was last read from
//! the forge, with the time it was read. Reading them is the delivery adapter's job.

/// A pull request, as last read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PullRequest {
    pub number: i64,
    pub title: String,
    pub state: PrState,
    pub url: String,
    pub head: String,
    /// The commit at the head of the pull request (what CI ran on).
    pub head_sha: Option<String>,
    /// When it was opened and merged (Unix seconds), and the commit the merge made.
    pub created_at: Option<i64>,
    pub merged_at: Option<i64>,
    pub merge_sha: Option<String>,
    /// `APPROVED`, `CHANGES_REQUESTED`, `REVIEW_REQUIRED`, or none.
    pub review: Option<String>,
    /// GitHub's merge state: `CLEAN`, `BLOCKED`, `BEHIND`, `DIRTY`, `UNSTABLE`…
    pub merge: Option<String>,
    pub checks: Checks,
    pub fetched_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrState {
    Open,
    Draft,
    Merged,
    Closed,
}

impl PrState {
    pub fn word(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Draft => "draft",
            Self::Merged => "merged",
            Self::Closed => "closed",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Some(match text {
            "open" => Self::Open,
            "draft" => Self::Draft,
            "merged" => Self::Merged,
            "closed" => Self::Closed,
            _ => return None,
        })
    }
}

/// The CI checks of a pull request.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Checks {
    pub passed: i64,
    pub failed: i64,
    pub pending: i64,
    /// The failing checks (`build-linux`) and where their logs are.
    pub failing: Vec<Failing>,
}

/// A failing CI check: its name and the page of its job, when GitHub gave one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failing {
    pub name: String,
    pub url: Option<String>,
}

impl Failing {
    /// The Actions run of the job (`…/actions/runs/<run>/job/<job>`), for `gh run view`.
    pub fn run_id(&self) -> Option<&str> {
        let url = self.url.as_deref()?;
        let rest = &url[url.find("/actions/runs/")? + "/actions/runs/".len()..];
        let id = rest.split('/').next()?;
        (!id.is_empty() && id.chars().all(|c| c.is_ascii_digit())).then_some(id)
    }
}

/// An unresolved review thread: where it is, who said what, and the diff around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Thread {
    pub pr_url: String,
    pub path: String,
    pub line: Option<i64>,
    pub author: String,
    pub body: String,
    pub hunk: String,
    pub url: String,
}
