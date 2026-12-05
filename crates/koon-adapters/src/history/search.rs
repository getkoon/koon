//! Search & Jump: a local full-text index (SQLite FTS5) of what the person and the agents
//! wrote in every conversation. Tool outputs are left out. Files are read from where the
//! last pass stopped (they only grow at the end), within a budget per pass.

use std::collections::HashSet;
use std::fs::File;
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use anyhow::Result;
use rusqlite::{Connection, OptionalExtension, params};

use super::read::Speaker;
use super::{AgentSession, claude, codex, cursor};
use crate::agents::AgentKind;

/// Lines longer than this are tool payloads, never what someone wrote.
const MAX_LINE: usize = 512 * 1024;

/// One passage found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub file: PathBuf,
    /// The passage with the matched words between `[` and `]`.
    pub snippet: String,
    pub speaker: Speaker,
}

/// The index file, in work's data folder.
pub fn path(data_dir: &Path) -> PathBuf {
    data_dir.join("search.sqlite")
}

pub struct Index {
    conn: Connection,
}

impl Index {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS docs (file TEXT PRIMARY KEY, offset INTEGER NOT NULL);
             CREATE VIRTUAL TABLE IF NOT EXISTS chunks USING fts5(
                 text, file UNINDEXED, speaker UNINDEXED, tokenize = 'unicode61 remove_diacritics 2');",
        )?;
        Ok(Self { conn })
    }

    /// Indexes what is new in these sessions; private ones are removed instead. Returns
    /// the bytes read (stops after `budget` bytes; the next pass goes on).
    pub fn update(
        &self,
        sessions: &[AgentSession],
        private: &HashSet<String>,
        budget: u64,
    ) -> Result<u64> {
        let mut read = 0;
        for session in sessions {
            if private.contains(&session.id) {
                self.forget(&session.file)?;
                continue;
            }
            if read >= budget {
                break;
            }
            read += self.index_file(session)?;
        }
        Ok(read)
    }

    fn index_file(&self, session: &AgentSession) -> Result<u64> {
        let key = session.file.to_string_lossy().into_owned();
        let Ok(len) = std::fs::metadata(&session.file).map(|m| m.len()) else {
            return Ok(0);
        };
        let stored: Option<i64> = self
            .conn
            .query_row("SELECT offset FROM docs WHERE file = ?1", [&key], |r| {
                r.get(0)
            })
            .optional()?;
        let mut offset = stored.and_then(|o| u64::try_from(o).ok()).unwrap_or(0);
        if len < offset {
            // Rewritten: start again.
            self.forget(&session.file)?;
            offset = 0;
        }
        if len == offset {
            return Ok(0);
        }
        let mut reader = BufReader::new(File::open(&session.file)?);
        reader.seek(SeekFrom::Start(offset))?;
        let tx = self.conn.unchecked_transaction()?;
        let mut line = Vec::new();
        let mut consumed = 0u64;
        loop {
            line.clear();
            let n = reader.read_until(b'\n', &mut line)?;
            if n == 0 || line.last() != Some(&b'\n') {
                break; // EOF, or a line still being written
            }
            consumed += n as u64;
            if n > MAX_LINE {
                continue;
            }
            let text = String::from_utf8_lossy(&line);
            let message = match session.agent {
                AgentKind::Claude if text.contains("tool_result") => None,
                AgentKind::Claude => claude::message(&text),
                AgentKind::Cursor => cursor::message(&text),
                AgentKind::Codex | AgentKind::OpenCode => codex::message(&text),
            };
            if let Some(m) = message {
                let speaker = if m.speaker == Speaker::You {
                    "you"
                } else {
                    "agent"
                };
                tx.execute(
                    "INSERT INTO chunks (text, file, speaker) VALUES (?1, ?2, ?3)",
                    params![m.text, key, speaker],
                )?;
            }
        }
        tx.execute(
            "INSERT INTO docs (file, offset) VALUES (?1, ?2)
             ON CONFLICT(file) DO UPDATE SET offset = excluded.offset",
            params![key, i64::try_from(offset + consumed)?],
        )?;
        tx.commit()?;
        Ok(consumed)
    }

    /// How much is indexed: conversations, passages.
    pub fn stats(&self) -> Result<(i64, i64)> {
        let docs = self
            .conn
            .query_row("SELECT count(*) FROM docs", [], |r| r.get(0))?;
        let chunks = self
            .conn
            .query_row("SELECT count(*) FROM chunks", [], |r| r.get(0))?;
        Ok((docs, chunks))
    }

    pub fn forget(&self, file: &Path) -> Result<()> {
        let key = file.to_string_lossy();
        self.conn
            .execute("DELETE FROM chunks WHERE file = ?1", [&key])?;
        self.conn
            .execute("DELETE FROM docs WHERE file = ?1", [&key])?;
        Ok(())
    }

    /// Passages containing every word (as prefixes), best first.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Hit>> {
        let words: Vec<String> = query
            .split_whitespace()
            .map(|w| {
                w.chars()
                    .filter(|c| c.is_alphanumeric())
                    .collect::<String>()
            })
            .filter(|w| !w.is_empty())
            .map(|w| format!("\"{w}\"*"))
            .collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT file, snippet(chunks, 0, '[', ']', '…', 14), speaker FROM chunks
             WHERE chunks MATCH ?1 ORDER BY rank LIMIT ?2",
        )?;
        let rows = stmt.query_map(
            params![words.join(" "), i64::try_from(limit).unwrap_or(50)],
            |r| {
                let speaker: String = r.get(2)?;
                Ok(Hit {
                    file: PathBuf::from(r.get::<_, String>(0)?),
                    snippet: r.get(1)?,
                    speaker: if speaker == "you" {
                        Speaker::You
                    } else {
                        Speaker::Agent
                    },
                })
            },
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::io::Write;

    use super::Index;
    use crate::agents::AgentKind;
    use crate::history::AgentSession;

    fn session(file: &std::path::Path, id: &str) -> AgentSession {
        AgentSession {
            agent: AgentKind::Claude,
            id: id.into(),
            cwd: "/x".into(),
            title: "t".into(),
            branch: None,
            updated_at: 0,
            file: file.to_path_buf(),
        }
    }

    fn append(file: &std::path::Path, lines: &[&str]) -> anyhow::Result<()> {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(file)?;
        for l in lines {
            writeln!(f, "{l}")?;
        }
        Ok(())
    }

    #[test]
    fn cursor_conversations_are_found_too() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("c.jsonl");
        append(
            &file,
            &[
                r#"{"role":"user","message":{"content":[{"type":"text","text":"<user_query>\nWhy is the vinyl scanner slow?\n</user_query>"}]}}"#,
            ],
        )?;
        let index = Index::in_memory()?;
        let cursor = AgentSession {
            agent: AgentKind::Cursor,
            ..session(&file, "c")
        };
        index.update(&[cursor], &HashSet::new(), u64::MAX)?;
        assert_eq!(index.search("vinyl scanner", 10)?.len(), 1);
        Ok(())
    }

    #[test]
    fn what_people_wrote_is_found_tool_output_is_not() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("a.jsonl");
        append(
            &file,
            &[
                r#"{"type":"user","message":{"content":"Why does the Denodo connection time out?"}}"#,
                r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"secret build output"}]}}"#,
                r#"{"type":"assistant","message":{"content":[{"type":"text","text":"The pool closes idle connections after 30 seconds."}]}}"#,
            ],
        )?;
        let index = Index::in_memory()?;
        index.update(&[session(&file, "a")], &HashSet::new(), u64::MAX)?;
        let hits = index.search("denodo time", 10)?;
        assert_eq!(hits.len(), 1);
        assert!(hits[0].snippet.contains("[Denodo]"), "{}", hits[0].snippet);
        assert!(
            index.search("connections idle", 10)?.len() == 1,
            "words in any order"
        );
        assert!(
            index.search("secret build", 10)?.is_empty(),
            "tool output is not indexed"
        );
        assert_eq!(index.stats()?, (1, 2), "one conversation, two passages");
        Ok(())
    }

    #[test]
    fn a_growing_file_is_read_from_where_it_stopped_and_private_ones_leave() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("a.jsonl");
        append(
            &file,
            &[r#"{"type":"user","message":{"content":"first question about lineage"}}"#],
        )?;
        let index = Index::in_memory()?;
        let s = [session(&file, "a")];
        index.update(&s, &HashSet::new(), u64::MAX)?;
        append(
            &file,
            &[r#"{"type":"user","message":{"content":"second question about lineage"}}"#],
        )?;
        index.update(&s, &HashSet::new(), u64::MAX)?;
        assert_eq!(
            index.search("lineage", 10)?.len(),
            2,
            "no duplicate, nothing missed"
        );
        let private: HashSet<String> = ["a".to_string()].into();
        index.update(&s, &private, u64::MAX)?;
        assert!(
            index.search("lineage", 10)?.is_empty(),
            "a private session leaves the index"
        );
        Ok(())
    }
}
