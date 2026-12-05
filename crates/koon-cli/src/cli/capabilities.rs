//! `koon capabilities`, `koon permissions` and `koon mcp-servers`: what agents can use
//! here, read from files; a server is started only by `koon mcp-servers --probe <name>`.

use anyhow::{Context as _, Result, bail};

use koon::context::Context;

pub fn list(ctx: &Context) -> Result<()> {
    let home = dirs::home_dir().unwrap_or_default();
    let root = &ctx.workspace.root;
    let found = koon::capabilities::inventory(root, &home);
    print!("{}", koon::capabilities::report(&found, root, &home));
    Ok(())
}

pub fn permissions(ctx: &Context) -> Result<()> {
    let home = dirs::home_dir().unwrap_or_default();
    let root = &ctx.workspace.root;
    let inventory = koon::capabilities::read_all(root, &home);
    print!(
        "{}",
        koon::capabilities::permissions_report(&inventory, root, &home)
    );
    Ok(())
}

pub fn mcp(ctx: &Context, probe: Option<&str>, agent: Option<&str>) -> Result<()> {
    let home = dirs::home_dir().unwrap_or_default();
    let inventory = koon::capabilities::read_all(&ctx.workspace.root, &home);
    if let Some(name) = probe {
        let agent = match agent {
            Some(text) => Some(
                koon::agents::AgentKind::parse(text)
                    .with_context(|| format!("unknown agent '{text}' (claude, codex, opencode)"))?,
            ),
            None => None,
        };
        let matching: Vec<_> = inventory
            .servers
            .iter()
            .filter(|s| s.name == name && agent.is_none_or(|a| s.agent == a))
            .collect();
        let server = match matching.as_slice() {
            [one] => *one,
            [] => bail!("no MCP server named {name}: koon mcp-servers lists them"),
            many => {
                let agents: Vec<&str> = many.iter().map(|s| s.agent.id()).collect();
                bail!(
                    "{name} is configured for {}: say which with --agent",
                    agents.join(", ")
                )
            }
        };
        println!("Probing {name} ({})…", server.source);
        println!("{}", koon::capabilities::probe::probe(server).line(name));
        return Ok(());
    }
    if inventory.servers.is_empty() {
        println!("No MCP server configured for Claude Code, Codex or OpenCode here.");
    }
    for s in &inventory.servers {
        println!(
            "  {:<22}{:<14}{:<24}{}",
            s.name,
            s.agent.name(),
            s.state.word(),
            s.source
        );
    }
    if !inventory.doctor.is_empty() {
        println!("\nDoctor");
    }
    for f in &inventory.doctor {
        println!("  ✕ {}  · {}", f.what, f.fix);
    }
    Ok(())
}
