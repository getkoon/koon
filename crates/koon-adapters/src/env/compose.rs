//! Services of a Docker Compose or process-compose file, read line by line (the files
//! keep a regular shape; no YAML library for two keys).

/// `(service, host ports)` under `services:`.
pub fn services(text: &str) -> Vec<(String, Vec<u16>)> {
    entries(text, "services:")
        .into_iter()
        .filter(|(name, _)| super::valid_name(name))
        .map(|(name, body)| (name, ports(&body)))
        .collect()
}

/// Process names under `processes:` (their ports are not declared there).
pub fn processes(text: &str) -> Vec<(String, Vec<u16>)> {
    entries(text, "processes:")
        .into_iter()
        .filter(|(name, _)| super::valid_name(name))
        .map(|(name, _)| (name, Vec::new()))
        .collect()
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

fn meaningful(line: &str) -> bool {
    let t = line.trim();
    !t.is_empty() && !t.starts_with('#')
}

/// The keys directly under a top-level `section`, each with its lines.
fn entries(text: &str, section: &str) -> Vec<(String, Vec<String>)> {
    let mut lines = text
        .lines()
        .skip_while(|l| l.trim_end() != section)
        .skip(1)
        .filter(|l| meaningful(l))
        .take_while(|l| indent(l) > 0)
        .peekable();
    let Some(level) = lines.peek().map(|l| indent(l)) else {
        return Vec::new();
    };
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for line in lines {
        match (indent(line) == level, out.last_mut()) {
            (true, _) => {
                let name = line.trim().trim_end_matches(':').trim_matches(['"', '\'']);
                out.push((name.to_string(), Vec::new()));
            }
            (false, Some((_, body))) => body.push(line.to_string()),
            (false, None) => {}
        }
    }
    out
}

/// Host ports in a service's `ports:` (short, inline and long syntax).
fn ports(body: &[String]) -> Vec<u16> {
    let mut out = Vec::new();
    let mut within: Option<usize> = None;
    for line in body {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("ports:") {
            within = Some(indent(line));
            // Inline: ports: ["8080:80", "5432:5432"]
            let inline = rest.trim().trim_start_matches('[').trim_end_matches(']');
            out.extend(inline.split(',').filter_map(host_port));
            continue;
        }
        let Some(level) = within else { continue };
        if indent(line) <= level && !t.starts_with('-') {
            within = None;
            continue;
        }
        let item = t.trim_start_matches('-').trim();
        match item.strip_prefix("published:") {
            Some(published) => {
                let published = defaults(published.trim().trim_matches(['"', '\'']));
                out.extend(published.parse::<u16>().ok());
            }
            None if !item.contains(": ") => out.extend(host_port(item)),
            None => {}
        }
    }
    out.dedup();
    out
}

/// `"8080:80"`, `127.0.0.1:8080:80/tcp`, `${PORT:-3000}:3000` → 8080, 8080, 3000. A
/// lone `3000` publishes on a port Docker picks: unknown here.
fn host_port(entry: &str) -> Option<u16> {
    let entry = defaults(entry.trim().trim_matches(['"', '\'']));
    let entry = entry.split('/').next()?;
    let parts: Vec<&str> = entry.split(':').collect();
    match parts.as_slice() {
        [.., host, _container] => host.parse().ok(),
        _ => None,
    }
}

/// `${PORT:-3000}` → `3000`: the default the file itself declares.
fn defaults(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let Some(end) = rest[start..].find('}') else {
            break;
        };
        let inner = &rest[start + 2..start + end];
        out.push_str(inner.split_once(":-").map_or("", |(_, d)| d));
        rest = &rest[start + end + 1..];
    }
    out.push_str(rest);
    out
}
