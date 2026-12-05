//! `koon search <words>`: every conversation of every agent on this machine (full text)
//! and every decision, dead end and next step of every project. The index catches up
//! first with what was written since (the newest sessions first, a bounded amount per
//! run); private sessions are never indexed.

use anyhow::{Context as _, Result};

use koon::context::Context;
use koon::history::{AgentSession, Roots, Speaker};

/// Bytes of conversations read per run, the newest sessions first.
const INDEX_BUDGET: u64 = 64 * 1024 * 1024;
/// Hits shown per kind.
const LIMIT: usize = 20;

/// Whether a text holds every word of the query, whatever the case.
fn matches(text: &str, words: &[String]) -> bool {
    let text = text.to_lowercase();
    words.iter().all(|w| text.contains(w.as_str()))
}

pub fn run(ctx: &Context, query: &str) -> Result<()> {
    let data_dir = ctx.settings.data_dir()?;
    let roots = Roots::home().context("cannot find the home directory")?;
    let sessions = koon::history::scan(&roots);
    let private = ctx.registry.private_sessions()?;
    let index = koon::history::search::Index::open(&koon::history::search::path(&data_dir))?;
    index.update(&sessions, &private, INDEX_BUDGET)?;
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let workspaces: Vec<_> = ctx.registry.recent()?.into_iter().map(|w| w.path).collect();
    let memory: Vec<_> = koon::history::memory::gather(&data_dir, &workspaces, &private)
        .into_iter()
        .filter(|m| matches(&m.text, &words))
        .take(LIMIT)
        .collect();
    let hits = index.search(query, LIMIT)?;
    if memory.is_empty() && hits.is_empty() {
        println!("Nothing found for “{query}”.");
    }
    for m in &memory {
        println!(
            "{:<9} {}  {}  · {}",
            m.kind.as_str(),
            koon::fit::line(&m.text, 90),
            m.task_title,
            m.project()
        );
    }
    let title_of =
        |file: &std::path::Path| sessions.iter().find(|s: &&AgentSession| s.file == file);
    for h in &hits {
        let who = match h.speaker {
            Speaker::You => "you",
            Speaker::Agent => "agent",
        };
        let (title, resume) = title_of(&h.file).map_or_else(
            || (h.file.display().to_string(), String::new()),
            |s| {
                (
                    format!("{} · {}", s.title, s.project()),
                    format!("  → koon session handoff {} --print", s.id),
                )
            },
        );
        println!(
            "{who:<9} {}  {}{resume}",
            koon::fit::line(&h.snippet, 90),
            koon::fit::line(&title, 60)
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::matches;

    #[test]
    fn every_word_must_be_there_whatever_the_case() {
        let words = vec!["pool".to_string(), "jdbc".to_string()];
        assert!(matches("Keep the JDBC pool at 20", &words));
        assert!(!matches("Keep the pool at 20", &words));
    }
}
