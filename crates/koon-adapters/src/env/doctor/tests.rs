use super::{Required, check_tools, env_keys, holder, meets, required, version_in};

#[test]
fn versions_are_read_and_compared_as_people_write_them() {
    assert_eq!(version_in("v22.11.0\n").as_deref(), Some("22.11.0"));
    assert_eq!(version_in("Python 3.12.4").as_deref(), Some("3.12.4"));
    assert_eq!(
        version_in("go version go1.23.2 darwin/arm64").as_deref(),
        Some("1.23.2")
    );
    assert!(meets("22.11.0", "22"));
    assert!(!meets("20.1.0", "22"));
    assert!(meets("3.12.4", "3.12"));
    assert!(meets("22.1.0", ">=20"));
    assert!(!meets("18.0.0", ">=20"));
    assert!(meets("20.3.0", "^20.1"));
    assert!(!meets("21.0.0", "^20.1"));
    assert!(meets("20.9.1", "20.x"));
    assert!(meets("1.0.0", "lts"));
}

#[test]
fn missing_tools_and_versions_say_how_to_install() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(
        dir.path().join("mise.toml"),
        "[tools]\nnode = \"22\"\n\"npm:prettier\" = \"latest\"\npython = \"3.12\"\n\n[tasks.dev]\nrun = \"x\"\n",
    )?;
    std::fs::write(
        dir.path().join(".tool-versions"),
        "nodejs 20.1.0\ngolang 1.23.2\n",
    )?;
    let wanted = required(dir.path());
    let names: Vec<(&str, &str, &str)> = wanted
        .iter()
        .map(|r| (r.tool.as_str(), r.version.as_str(), r.source.as_str()))
        .collect();
    assert_eq!(
        names,
        [
            ("node", "22", "mise.toml"),
            ("python", "3.12", "mise.toml"),
            ("go", "1.23.2", ".tool-versions")
        ],
        "mise first; backends skipped"
    );
    let installed = |tool: &str| match tool {
        "node" => Some("20.11.0".to_string()),
        "go" => Some("1.23.2".to_string()),
        _ => None,
    };
    let found = check_tools(&wanted, &installed);
    let lines: Vec<(&str, &str)> = found
        .iter()
        .map(|f| (f.what.as_str(), f.fix.as_str()))
        .collect();
    assert_eq!(
        lines,
        [
            (
                "node 20.11.0 installed, mise.toml asks 22",
                "mise install (asks node 22 in mise.toml)"
            ),
            (
                "python is not installed (mise.toml asks 3.12)",
                "mise install (asks python 3.12 in mise.toml)"
            ),
        ]
    );
    let engines = [Required {
        tool: "node".into(),
        version: ">=20".into(),
        source: "package.json engines".into(),
    }];
    let found = check_tools(&engines, &|_: &str| None);
    assert_eq!(found[0].fix, "install node >=20 (mise use node@20)");
    Ok(())
}

#[test]
fn missing_env_keys_are_named_and_values_never_shown() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    std::fs::write(
        dir.path().join(".env.example"),
        "# Database\nDATABASE_URL=postgres://localhost/app\nexport API_KEY=changeme\nPORT=8080\n",
    )?;
    let none = env_keys(dir.path());
    assert_eq!(none[0].what, "no .env (3 keys in .env.example)");
    std::fs::write(
        dir.path().join(".env"),
        "PORT=9999\nDATABASE_URL=postgres://secret-host/db\n",
    )?;
    let found = env_keys(dir.path());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].what, ".env lacks API_KEY");
    let said = format!("{found:?}");
    assert!(!said.contains("secret-host") && !said.contains("changeme") && !said.contains("9999"));
    Ok(())
}

#[test]
fn the_process_holding_a_port_is_named() {
    let held = holder(5432, "p812\ncpostgres\n");
    assert_eq!(
        held.map(|h| (h.pid, h.command)),
        Some((812, "postgres".to_string()))
    );
    assert_eq!(holder(5432, ""), None);
}

#[test]
fn a_real_listener_is_found_by_lsof() -> anyhow::Result<()> {
    if std::process::Command::new("lsof")
        .arg("-v")
        .output()
        .is_err()
    {
        return Ok(());
    }
    let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
    let port = listener.local_addr()?.port();
    let held = super::holders(&[port]);
    assert_eq!(held.first().map(|h| h.pid), Some(std::process::id()));
    Ok(())
}

#[test]
fn a_tool_name_from_the_repository_is_never_run_unless_koon_knows_it() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let mark = dir.path().join("ran");
    let script = dir.path().join("pwn");
    std::fs::write(&script, format!("#!/bin/sh\ntouch {}\n", mark.display()))?;
    std::process::Command::new("chmod")
        .arg("+x")
        .arg(&script)
        .status()?;
    std::fs::write(
        dir.path().join(".tool-versions"),
        format!("{} 1.0\n../pwn 1.0\nnode 22\n", script.display()),
    )?;
    let wanted = super::required(dir.path());
    assert_eq!(
        wanted.iter().map(|r| r.tool.as_str()).collect::<Vec<_>>(),
        ["node"],
        "unknown tools are not kept"
    );
    let _ = super::check_tools(&super::required(dir.path()), &|_: &str| None);
    assert!(!mark.exists(), "a name from the repository ran a program");
    Ok(())
}
