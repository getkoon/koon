//! The context banner printed just before an agent starts: three or four calm lines
//! saying what you are working on. Built from cached data only — never waits for the network.

use crate::app::Data;
use koon_engine::time;

const ACCENT: &str = "\x1b[34m";
const BOLD: &str = "\x1b[1m";
const DIM: &str = "\x1b[2m";
const RESET: &str = "\x1b[0m";

/// The task comes from the session's task, else from a `T-<n>` key in the branch name,
/// else there is no banner.
/// The two marks the banner draws with.
pub struct Marks {
    pub bar: &'static str,
    pub sep: &'static str,
}

/// The marks of a symbol set: Unicode, or plain ASCII for terminals that need it.
pub fn marks(set: koon_adapters::settings::SymbolSet) -> Marks {
    match set {
        koon_adapters::settings::SymbolSet::Unicode => Marks {
            bar: "▎", sep: "·"
        },
        koon_adapters::settings::SymbolSet::Ascii => Marks { bar: "|", sep: "." },
    }
}

pub fn banner_lines(data: &Data, task_id: Option<i64>, sym: &Marks) -> Vec<String> {
    let task_id = task_id.or_else(|| {
        data.branch
            .as_deref()
            .and_then(|b| koon_engine::identity::task_of(b, &data.issues, &data.tasks))
    });
    let Some(task) = task_id.and_then(|id| data.task(id)) else {
        return Vec::new();
    };
    let bar = format!("{ACCENT}{}{RESET} ", sym.bar);
    let first = match data.issue_of(task.id) {
        Some(issue) => {
            let provider = koon_adapters::trackers::Provider::parse(&issue.provider)
                .map_or_else(|| issue.provider.clone(), |p| p.name().to_string());
            let priority = issue
                .priority
                .as_ref()
                .map_or_else(String::new, |p| format!(" {} {p}", sym.sep));
            format!(
                "{bar}{BOLD}{}{RESET}  {}   {DIM}{provider} {} {}{priority}{RESET}",
                issue.key, issue.title, sym.sep, issue.status
            )
        }
        None => format!(
            "{bar}{BOLD}{}{RESET}  {}   {DIM}Local {} {}{RESET}",
            task.key(),
            task.title,
            sym.sep,
            task.status.label()
        ),
    };
    let mut lines = vec![first];
    if let Some(description) = task.description.as_deref().and_then(|d| d.lines().next()) {
        lines.push(format!("{bar}{description}"));
    }
    let plan = data.plan(task.id);
    if !plan.is_empty() {
        let done = plan.iter().filter(|s| s.done).count();
        let next = plan.iter().find(|s| !s.done).map_or_else(
            || "all steps done".to_string(),
            |s| format!("next: {}", s.text),
        );
        lines.push(format!(
            "{bar}plan {done}/{} {} {next}",
            plan.len(),
            sym.sep
        ));
    }
    lines.push(format!(
        "{bar}{DIM}{}{RESET}",
        context_line(data, task.id, sym.sep)
    ));
    lines
}

fn context_line(data: &Data, task_id: i64, sep: &str) -> String {
    let mut parts = Vec::new();
    if let Some(branch) = &data.branch {
        parts.push(branch.clone());
    }
    if let Some(changes) = &data.changes {
        let changed = changes.files.len();
        parts.push(format!(
            "{changed} changed file{}",
            if changed == 1 { "" } else { "s" }
        ));
    }
    if let Some(url) = data.issue_of(task_id).and_then(|i| i.url.clone()) {
        parts.push(url);
    }
    if let Some(last) = data.sessions_for(task_id).next() {
        parts.push(format!(
            "last session {} ({})",
            time::ago(last.last_seen_at, data.now),
            last.agent
        ));
    }
    parts.join(&format!(" {sep} "))
}

#[cfg(test)]
mod tests {
    use super::banner_lines;
    use super::marks;
    use crate::app::Data;
    use koon_adapters::settings::SymbolSet;
    use koon_engine::store::{PlanStep, Task, TaskStatus};

    fn data() -> Data {
        let task = Task {
            id: 3,
            title: "JDBC types".into(),
            description: Some("Oracle NUMBER\nsecond line".into()),
            status: TaskStatus::InProgress,
            source: "local".into(),
            created_at: 0,
            updated_at: 0,
            done_at: None,
        };
        let step = |id, text: &str, done| PlanStep {
            id,
            task_id: 3,
            position: id,
            text: text.into(),
            done,
        };
        Data {
            branch: Some("feat/T-3-jdbc".into()),
            tasks: vec![task],
            plans: [(
                3,
                vec![step(1, "Inspect", true), step(2, "Resolve types", false)],
            )]
            .into(),
            ..Data::default()
        }
    }

    fn plain(lines: &[String]) -> String {
        let mut out = String::new();
        let mut in_escape = false;
        for c in lines.join("\n").chars() {
            match (in_escape, c) {
                (false, '\x1b') => in_escape = true,
                (true, 'm') => in_escape = false,
                (false, c) => out.push(c),
                _ => {}
            }
        }
        out
    }

    #[test]
    fn banner_shows_task_status_description_plan_and_context() {
        let lines = banner_lines(&data(), Some(3), &marks(SymbolSet::Unicode));
        let text = plain(&lines);
        assert!(
            (3..=4).contains(&lines.len()),
            "three or four lines: {text}"
        );
        for expected in [
            "T-3",
            "JDBC types",
            "In progress",
            "Oracle NUMBER",
            "plan 1/2",
            "next: Resolve types",
            "feat/T-3-jdbc",
        ] {
            assert!(text.contains(expected), "missing {expected}: {text}");
        }
        assert!(!text.contains("second line"));
    }

    #[test]
    fn task_comes_from_the_branch_when_none_is_chosen_and_ascii_is_respected() {
        let text = plain(&banner_lines(&data(), None, &marks(SymbolSet::Ascii)));
        assert!(text.contains("T-3") && text.is_ascii(), "{text}");
    }

    #[test]
    fn no_task_means_no_banner() {
        let data = Data {
            branch: Some("main".into()),
            ..data()
        };
        assert!(banner_lines(&data, None, &marks(SymbolSet::Unicode)).is_empty());
    }
}
