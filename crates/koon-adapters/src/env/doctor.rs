//! Environment Doctor and Smart Ports: what the project asks for and this machine lacks —
//! tools and versions (mise, .tool-versions, package.json engines), `.env` keys missing
//! against `.env.example` (names only: values are never kept nor shown) — and who holds a
//! port the project needs.

use std::path::Path;

pub use koon_engine::finding::Finding;

/// A tool the project asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Required {
    pub tool: String,
    /// `22`, `3.12.1`, `>=20`.
    pub version: String,
    pub source: String,
}

/// The tools the project's files ask for.
pub fn required(root: &Path) -> Vec<Required> {
    let read = |name: &str| std::fs::read_to_string(root.join(name)).ok();
    let mut out = Vec::new();
    let mut add = |tool: &str, version: &str, source: &str| {
        // Only tools koon knows: a name from the repository is never run.
        let Some((tool, _, _)) = known(tool) else {
            return;
        };
        if !out.iter().any(|r: &Required| r.tool == tool) {
            out.push(Required {
                tool: tool.to_string(),
                version: version.trim().trim_matches('"').to_string(),
                source: source.to_string(),
            });
        }
    };
    if let Some(text) = read("mise.toml").or_else(|| read(".mise.toml")) {
        let tools = text
            .lines()
            .skip_while(|l| l.trim() != "[tools]")
            .skip(1)
            .take_while(|l| !l.trim_start().starts_with('['));
        for (tool, version) in tools.filter_map(|l| l.split_once('=')) {
            let tool = tool.trim().trim_matches('"');
            // Backends (`npm:prettier`) and tables are not plain tools.
            if !tool.contains(':') && version.trim().starts_with('"') {
                add(tool, version, "mise.toml");
            }
        }
    }
    if let Some(text) = read(".tool-versions") {
        for line in text.lines().filter(|l| !l.trim_start().starts_with('#')) {
            if let Some((tool, version)) = line.trim().split_once(char::is_whitespace) {
                add(tool, version, ".tool-versions");
            }
        }
    }
    let engines = read("package.json")
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|json| json.get("engines")?.as_object().cloned())
        .unwrap_or_default();
    for (tool, version) in &engines {
        if let Some(version) = version.as_str() {
            add(tool, version, "package.json engines");
        }
    }
    out
}

/// The tools koon knows how to ask for a version: (names files use, program, its
/// arguments). A name from the repository is only ever matched against this list —
/// never run as it is written.
const TOOLS: [(&[&str], &str, &[&str]); 14] = [
    (&["node", "nodejs"], "node", &["--version"]),
    (&["npm"], "npm", &["--version"]),
    (&["pnpm"], "pnpm", &["--version"]),
    (&["yarn"], "yarn", &["--version"]),
    (&["bun"], "bun", &["--version"]),
    (&["deno"], "deno", &["--version"]),
    (&["python"], "python3", &["--version"]),
    (&["ruby"], "ruby", &["--version"]),
    (&["go", "golang"], "go", &["version"]),
    (&["rust"], "rustc", &["--version"]),
    (&["java"], "java", &["-version"]),
    (&["php"], "php", &["--version"]),
    (&["elixir"], "elixir", &["--version"]),
    (&["terraform"], "terraform", &["version"]),
];

/// The known tool a name means, as `(canonical name, program, arguments)`.
fn known(name: &str) -> Option<(&'static str, &'static str, &'static [&'static str])> {
    TOOLS
        .iter()
        .find(|(names, _, _)| names.contains(&name))
        .map(|(names, program, args)| (names[0], *program, *args))
}

/// The first `x.y.z` in a program's answer.
pub fn version_in(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .map(|w| w.trim_matches('.'))
        .find(|w| w.contains('.') && w.starts_with(|c: char| c.is_ascii_digit()))
        .map(str::to_string)
}

/// Whether an installed version meets a request: `22` (same major), `3.12` (prefix),
/// `>=20`, `^20`, `~20.1`, `20.x`. Anything else (`lts`, `latest`) is met.
pub fn meets(installed: &str, wanted: &str) -> bool {
    let numbers = |v: &str| -> Vec<u64> { v.split('.').map_while(|p| p.parse().ok()).collect() };
    let have = numbers(installed);
    let wanted = wanted.trim();
    if let Some(min) = wanted.strip_prefix(">=") {
        return have >= numbers(min.trim());
    }
    let base = wanted
        .trim_start_matches(['^', '~', 'v'])
        .trim_end_matches(".x");
    let need = numbers(base);
    if need.is_empty() {
        return true;
    }
    match wanted.chars().next() {
        Some('^') => have.first() == need.first() && have >= need,
        _ => have.starts_with(&need),
    }
}

/// Tools that are missing or at the wrong version, given how to read a version.
pub fn check_tools(
    required: &[Required],
    version_of: &dyn Fn(&str) -> Option<String>,
) -> Vec<Finding> {
    let install = |r: &Required| match r.source.as_str() {
        "package.json engines" => format!(
            "install {} {} (mise use {}@{})",
            r.tool,
            r.version,
            r.tool,
            r.version.trim_start_matches(['>', '=', '^', '~'])
        ),
        _ => format!(
            "mise install (asks {} {} in {})",
            r.tool, r.version, r.source
        ),
    };
    required
        .iter()
        .filter_map(|r| match version_of(&r.tool) {
            None => Some(Finding {
                what: format!(
                    "{} is not installed ({} asks {})",
                    r.tool, r.source, r.version
                ),
                fix: install(r),
            }),
            Some(have) if !meets(&have, &r.version) => Some(Finding {
                what: format!(
                    "{} {have} installed, {} asks {}",
                    r.tool, r.source, r.version
                ),
                fix: install(r),
            }),
            Some(_) => None,
        })
        .collect()
}

/// The version a tool on this machine answers (runs `<tool> --version`).
pub fn installed_version(tool: &str) -> Option<String> {
    let (_, program, args) = known(tool)?;
    let output = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .output()
        .ok()?;
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    version_in(&text)
}

/// The key names of an env file; values are dropped as each line is read.
fn keys(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.trim_start_matches("export ").split_once('='))
        .map(|(key, _)| key.trim().to_string())
        .collect()
}

/// Keys `.env.example` declares and `.env` lacks — by name only.
pub fn env_keys(root: &Path) -> Vec<Finding> {
    let Ok(example) = std::fs::read_to_string(root.join(".env.example")) else {
        return Vec::new();
    };
    let wanted = keys(&example);
    let have = std::fs::read_to_string(root.join(".env")).map(|t| keys(&t));
    match have {
        Err(_) if !wanted.is_empty() => vec![Finding {
            what: format!("no .env ({} keys in .env.example)", wanted.len()),
            fix: "cp .env.example .env, then fill in the values".into(),
        }],
        Err(_) => Vec::new(),
        Ok(have) => {
            let missing: Vec<String> = wanted.into_iter().filter(|k| !have.contains(k)).collect();
            if missing.is_empty() {
                return Vec::new();
            }
            vec![Finding {
                what: format!(".env lacks {}", missing.join(", ")),
                fix: "add them to .env (see .env.example)".into(),
            }]
        }
    }
}

/// Everything the doctor finds (runs each tool's `--version`: call it on a thread).
pub fn check(root: &Path) -> Vec<Finding> {
    let mut found = check_tools(&required(root), &installed_version);
    found.extend(env_keys(root));
    found
}

/// A process listening on a port.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Holder {
    pub port: u16,
    pub pid: u32,
    pub command: String,
}

/// Who listens on each of these ports (`lsof`), if anyone.
pub fn holders(ports: &[u16]) -> Vec<Holder> {
    ports
        .iter()
        .filter_map(|port| {
            let output = std::process::Command::new("lsof")
                .args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-Fpc"])
                .stdin(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .output()
                .ok()?;
            holder(*port, &String::from_utf8_lossy(&output.stdout))
        })
        .collect()
}

/// `lsof -F pc` output: `p812` then `cpostgres`.
pub fn holder(port: u16, text: &str) -> Option<Holder> {
    let pid = text
        .lines()
        .find_map(|l| l.strip_prefix('p')?.parse().ok())?;
    let command = text
        .lines()
        .find_map(|l| l.strip_prefix('c'))
        .unwrap_or("?")
        .to_string();
    Some(Holder { port, pid, command })
}

#[cfg(test)]
mod tests;
