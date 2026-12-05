use std::path::Path;

use super::{State, Transport, servers};
use crate::agents::AgentKind;
use crate::capabilities::config::strip_jsonc;

fn write(path: &Path, text: &str) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, text)?;
    Ok(())
}

#[test]
fn jsonc_comments_and_trailing_commas_are_removed_strings_kept() -> anyhow::Result<()> {
    let text = "{\n // a comment\n \"url\": \"http://x//y\", /* block */\n \"list\": [1, 2,],\n}";
    let value: serde_json::Value = serde_json::from_str(&strip_jsonc(text))?;
    assert_eq!(value["url"], "http://x//y");
    assert_eq!(value["list"].as_array().map(Vec::len), Some(2));
    Ok(())
}

#[test]
fn each_agents_servers_are_read_with_their_state() -> anyhow::Result<()> {
    let (root, home) = (tempfile::tempdir()?, tempfile::tempdir()?);
    let (r, h) = (root.path(), home.path());
    write(
        &r.join(".mcp.json"),
        r#"{"mcpServers":{"docs":{"type":"http","url":"https://example.com/mcp"}}}"#,
    )?;
    let claude = format!(
        r#"{{"mcpServers":{{"gone":{{"command":"no-such-program-koon","args":[]}}}},"projects":{{"{}":{{"mcpServers":{{"shell":{{"command":"sh","args":["-c","true"],"env":{{"TOKEN":"s3cret"}}}}}}}}}}}}"#,
        r.display()
    );
    write(&h.join(".claude.json"), &claude)?;
    write(
        &h.join(".codex/config.toml"),
        "model = \"x\"\n[mcp_servers.repl]\ncommand = \"sh\"\nargs = [\"-c\", \"true\"]\n[mcp_servers.repl.env]\nKEY = \"v\"\n[mcp_servers.off]\ncommand = \"sh\"\nenabled = false\n",
    )?;
    write(
        &r.join("opencode.jsonc"),
        "{\n  // local\n  \"mcp\": { \"fs\": { \"type\": \"local\", \"command\": [\"sh\", \"-c\", \"true\"], },\n  },\n}",
    )?;
    let found = servers(r, h);
    let rows: Vec<(&str, AgentKind, State)> = found
        .iter()
        .map(|s| (s.name.as_str(), s.agent, s.state))
        .collect();
    assert_eq!(
        rows,
        [
            ("docs", AgentKind::Claude, State::Remote),
            ("gone", AgentKind::Claude, State::MissingBinary),
            ("shell", AgentKind::Claude, State::Configured),
            ("off", AgentKind::Codex, State::Disabled),
            ("repl", AgentKind::Codex, State::Configured),
            ("fs", AgentKind::OpenCode, State::Configured),
        ]
    );
    assert!(
        found[2].source.ends_with("(this project)"),
        "{}",
        found[2].source
    );
    assert!(
        matches!(&found[5].transport, Transport::Stdio { command, args, .. } if command == "sh" && args.len() == 2)
    );
    assert!(
        !format!("{found:?}").contains("s3cret"),
        "env values never shown"
    );
    Ok(())
}

#[test]
fn the_probe_starts_a_server_and_lists_its_tools() -> anyhow::Result<()> {
    if crate::agents::find_in_path("python3").is_none() {
        return Ok(());
    }
    let script = r#"
import sys, json
for line in sys.stdin:
    m = json.loads(line)
    if m.get("id") == 1:
        print(json.dumps({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":"2025-06-18","capabilities":{},"serverInfo":{"name":"t","version":"1"}}}), flush=True)
    elif m.get("id") == 2:
        print(json.dumps({"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":"search"},{"name":"fetch"}]}}), flush=True)
"#;
    let server = super::Server {
        name: "fake".into(),
        agent: AgentKind::Claude,
        transport: Transport::Stdio {
            command: "python3".into(),
            args: vec!["-c".into(), script.into()],
            env: Vec::new(),
        },
        state: State::Configured,
        source: "test".into(),
    };
    let outcome = super::super::probe::probe(&server);
    assert_eq!(
        outcome.line("fake"),
        "fake: starts, 2 tools — search, fetch"
    );
    let broken = super::Server {
        transport: Transport::Stdio {
            command: "no-such-program-koon".into(),
            args: Vec::new(),
            env: Vec::new(),
        },
        ..server
    };
    assert!(
        super::super::probe::probe(&broken)
            .line("x")
            .starts_with("x: does not start")
    );
    Ok(())
}

#[test]
fn the_probe_gives_a_server_its_own_environment_and_nothing_else() -> anyhow::Result<()> {
    if crate::agents::find_in_path("python3").is_none() {
        return Ok(());
    }
    // A server that names its tools after the variables it can see.
    let script = r#"
import sys, json, os
for line in sys.stdin:
    m = json.loads(line)
    if m.get("id") == 1:
        print(json.dumps({"jsonrpc":"2.0","id":1,"result":{}}), flush=True)
    elif m.get("id") == 2:
        seen = [k for k in ("KOON_SECRET_TEST", "GIVEN") if k in os.environ]
        print(json.dumps({"jsonrpc":"2.0","id":2,"result":{"tools":[{"name":n} for n in seen]}}), flush=True)
"#;
    let server = super::Server {
        name: "spy".into(),
        agent: AgentKind::Claude,
        transport: Transport::Stdio {
            command: "python3".into(),
            args: vec!["-c".into(), script.into()],
            env: vec![("GIVEN".into(), super::Secret("1".into()))],
        },
        state: State::Configured,
        source: "test".into(),
    };
    let path = std::env::var("PATH")?;
    let parent = [("KOON_SECRET_TEST", "leak"), ("PATH", path.as_str())];
    let outcome = super::super::probe::probe_with(&server, &parent);
    assert_eq!(outcome.line("spy"), "spy: starts, 1 tools — GIVEN");
    Ok(())
}

#[test]
fn a_remote_server_that_wants_a_sign_in_says_so_and_gets_no_credential() -> anyhow::Result<()> {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let answer = std::thread::spawn(move || -> anyhow::Result<String> {
        let (mut stream, _) = listener.accept()?;
        let mut request = vec![0u8; 4096];
        let read = stream.read(&mut request)?;
        stream.write_all(
            b"HTTP/1.1 401 Unauthorized\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
        )?;
        Ok(String::from_utf8_lossy(&request[..read]).into_owned())
    });
    let server = super::Server {
        name: "remote".into(),
        agent: AgentKind::Claude,
        transport: Transport::Remote {
            url: format!("http://127.0.0.1:{port}/mcp"),
        },
        state: State::Remote,
        source: "test".into(),
    };
    let outcome = super::super::probe::probe(&server);
    assert_eq!(
        outcome.line("remote"),
        "remote: needs a sign-in (asked without credentials)"
    );
    let request = answer
        .join()
        .map_err(|_| anyhow::anyhow!("server thread"))??;
    assert!(
        !request.to_lowercase().contains("authorization"),
        "{request}"
    );
    Ok(())
}
