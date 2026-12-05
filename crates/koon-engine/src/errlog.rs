//! Errors told quietly: one line on the tab where it happened (what failed, what to do),
//! and the whole story in a log file (`koon doctor` says where). Secrets never reach it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

/// The log of this process, once `init` named it (tests and hooks do not log).
static LOG: OnceLock<PathBuf> = OnceLock::new();

/// The last entry written: the same failure repeating (a reload) is logged once.
static LAST: Mutex<String> = Mutex::new(String::new());

/// Past this size the log starts again, the previous one kept as `koon.log.1`.
const MAX_BYTES: u64 = 512 * 1024;

/// Cells of the cause shown in a notice; the rest is in the log.
const CAUSE_CELLS: usize = 90;

/// Words after which the next word is a secret (`Bearer abc`, `token: abc`).
const SECRET_WORDS: [&str; 7] = [
    "bearer",
    "basic",
    "token",
    "authorization",
    "password",
    "secret",
    "apikey",
];

/// Shorter opaque words are kept: ids, hashes and versions stay readable.
const OPAQUE_MIN: usize = 32;

const HIDDEN: &str = "***";

/// Logs into `data_dir` from now on.
pub fn init(data_dir: &Path) {
    let _first = LOG.set(crate::paths::log_file(data_dir));
}

/// The same line, as a short text for the person: logged, then summed up.
pub fn say(what: &str, err: &anyhow::Error, next: &str) -> String {
    record(what, &format!("{err:#}"));
    line(what, &err.root_cause().to_string(), next)
}

/// The one line of a failure: `what: cause · next`, secrets hidden, cause cut.
pub fn line(what: &str, cause: &str, next: &str) -> String {
    let cause = crate::fit::line(&redact(cause), CAUSE_CELLS);
    format!("{what}: {cause} · {next}")
}

/// Writes a failure to the log of this process, if there is one.
pub fn record(what: &str, detail: &str) {
    let Some(path) = LOG.get() else {
        return;
    };
    let entry = format!("{what}: {detail}");
    if let Ok(mut last) = LAST.lock() {
        if *last == entry {
            return;
        }
        *last = entry;
    }
    // The log is the last resort: when it cannot be written there is nowhere left to
    // tell (stderr would draw over the screen); the notice still shows.
    let _logged = append(path, crate::time::now(), what, detail);
}

/// Appends one entry, secrets hidden; starts a new file past `MAX_BYTES`.
pub fn append(path: &Path, at: i64, what: &str, detail: &str) -> std::io::Result<()> {
    if std::fs::metadata(path).is_ok_and(|m| m.len() > MAX_BYTES) {
        std::fs::rename(path, path.with_extension("log.1"))?;
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let detail = redact(detail).replace('\n', "\n    ");
    writeln!(file, "{at} {what}: {detail}")
}

/// The last entry of the log at `path`: when (Unix seconds) and what.
pub fn last(path: &Path) -> Option<(i64, String)> {
    let text = std::fs::read_to_string(path).ok()?;
    let entry = text.lines().rev().find(|l| !l.starts_with(' '))?;
    let (at, what) = entry.split_once(' ')?;
    Some((at.parse().ok()?, what.to_string()))
}

/// Hides what looks like a secret: the word after `Bearer`, `token:` and the like, the
/// value of `token=`, the password of a URL, long opaque strings.
pub fn redact(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut hide_next = false;
    for word in text.split(' ') {
        let bare = word
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_lowercase();
        let announces = SECRET_WORDS.contains(&bare.as_str());
        let hidden = if hide_next && !word.is_empty() && !announces {
            HIDDEN.to_string()
        } else {
            redact_word(word)
        };
        hide_next = announces || (hide_next && word.is_empty());
        out.push(hidden);
    }
    out.join(" ")
}

fn redact_word(word: &str) -> String {
    if let Some((scheme, rest)) = word.split_once("://")
        && let Some((_, host)) = rest.split_once('@')
    {
        return format!("{scheme}://{HIDDEN}@{host}");
    }
    if let Some((key, _)) = word.split_once('=') {
        let lower = key.to_lowercase();
        if SECRET_WORDS.iter().any(|s| lower.ends_with(s)) || lower.ends_with("key") {
            return format!("{key}={HIDDEN}");
        }
    }
    // Session ids are uuids: the log must still name them.
    let id = uuid::Uuid::parse_str(word.trim_matches(|c: char| !c.is_ascii_alphanumeric())).is_ok();
    let opaque = !id
        && word.len() >= OPAQUE_MIN
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_+=.".contains(c))
        && word.chars().any(|c| c.is_ascii_digit())
        && word.chars().any(|c| c.is_ascii_alphabetic());
    if opaque {
        HIDDEN.to_string()
    } else {
        word.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::{append, last, line, redact};

    #[test]
    fn secrets_never_reach_the_log() {
        let cases = [
            (
                "Authorization: Bearer lin_api_x9Q2",
                "Authorization: Bearer ***",
            ),
            ("token: abc123", "token: ***"),
            (
                "GET https://me:hunter2@jira.example.com/rest",
                "GET https://***@jira.example.com/rest",
            ),
            ("url ?api_key=s3cr3t&x", "url ?api_key=***"),
            (
                "key ghp_1a2b3c4d5e6f7g8h9i0jaaaabbbbccccdddd rejected",
                "key *** rejected",
            ),
        ];
        for (text, want) in cases {
            assert_eq!(redact(text), want, "{text}");
        }
    }

    #[test]
    fn ordinary_words_paths_and_ids_stay() {
        let text = "Cannot open /Users/me/code/catalog: S-42 exit 1 at 3f2a9c1 (HTTP 401) \
                    session 0b6f1c2e-9a7d-4c1e-8f00-12ab34cd56ef";
        assert_eq!(redact(text), text);
    }

    #[test]
    fn a_notice_says_what_failed_why_and_what_to_do() {
        let text = line(
            "Linear sync failed",
            "HTTP 401 Unauthorized for Bearer lin_api_secret",
            "koon tracker connect linear",
        );
        assert_eq!(
            text,
            "Linear sync failed: HTTP 401 Unauthorized for Bearer *** · koon tracker connect linear"
        );
    }

    #[test]
    fn the_log_keeps_the_details_and_its_last_entry_is_found() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("koon.log");
        append(&path, 1, "Sync failed", "first")?;
        append(
            &path,
            2,
            "Agent did not start",
            "spawn claude\ncaused by: not found; token=abc",
        )?;
        let text = std::fs::read_to_string(&path)?;
        assert!(text.contains("caused by: not found; token=***"), "{text}");
        assert_eq!(
            last(&path),
            Some((2, "Agent did not start: spawn claude".to_string()))
        );
        Ok(())
    }
}
