//! The agents' configuration files, read the same way everywhere: where each lives, and
//! JSON (with JSONC comments and trailing commas) or TOML read into one JSON value.

use std::path::{Path, PathBuf};

/// Codex's `config.toml`, the person's then the project's.
pub fn codex(root: &Path, home: &Path) -> [PathBuf; 2] {
    [
        home.join(".codex/config.toml"),
        root.join(".codex/config.toml"),
    ]
}

/// OpenCode's `opencode.json(c)`, the person's then the project's.
pub fn opencode(root: &Path, home: &Path) -> [PathBuf; 4] {
    [
        home.join(".config/opencode/opencode.json"),
        home.join(".config/opencode/opencode.jsonc"),
        root.join("opencode.json"),
        root.join("opencode.jsonc"),
    ]
}

/// Claude Code's settings, the person's then the project's shared and local ones.
pub fn claude_settings(root: &Path, home: &Path) -> [PathBuf; 3] {
    [
        home.join(".claude/settings.json"),
        root.join(".claude/settings.json"),
        root.join(".claude/settings.local.json"),
    ]
}

/// A JSON or JSONC file; strict JSON is tried first (large files stay fast).
pub fn json(path: &Path) -> Option<serde_json::Value> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str(&text)
        .or_else(|_| serde_json::from_str(&strip_jsonc(&text)))
        .ok()
}

/// A TOML file, as the same JSON value the JSON readers take.
pub fn toml(path: &Path) -> Option<serde_json::Value> {
    let table = std::fs::read_to_string(path)
        .ok()?
        .parse::<toml::Table>()
        .ok()?;
    serde_json::to_value(table).ok()
}

/// JSONC → JSON: `//` and `/* */` comments and trailing commas removed, strings kept.
/// One pass: a comma waits for the next significant character to know if it trails.
pub fn strip_jsonc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let (mut in_string, mut comma) = (false, false);
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                '\\' => out.extend(chars.next()),
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match (c, chars.peek()) {
            ('/', Some('/')) => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut last = ' ';
                for n in chars.by_ref() {
                    if last == '*' && n == '/' {
                        break;
                    }
                    last = n;
                }
            }
            (',', _) => comma = true,
            (w, _) if w.is_whitespace() => out.push(w),
            _ => {
                if comma && !matches!(c, '}' | ']') {
                    out.push(',');
                }
                comma = false;
                in_string = c == '"';
                out.push(c);
            }
        }
    }
    out
}
