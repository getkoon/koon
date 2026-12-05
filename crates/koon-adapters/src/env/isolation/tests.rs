use super::{OVERRIDE, label, plan};
use crate::env::{Environment, Service};

fn env() -> Environment {
    let service = |name: &str, ports: &[u16]| Service {
        name: name.into(),
        ports: ports.to_vec(),
        source: "docker-compose.yml".into(),
        runner: crate::env::Runner::Compose,
    };
    Environment {
        services: vec![
            service("api", &[8080, 9090]),
            service("db", &[5432]),
            service("worker", &[]),
        ],
        ..Environment::default()
    }
}

#[test]
fn each_worktree_gets_its_project_name_and_moved_ports_explained_first() -> anyhow::Result<()> {
    let iso = plan(&env(), "shop-refactor-nav", 100)
        .ok_or_else(|| anyhow::anyhow!("a Compose project can be isolated"))?;
    assert_eq!(
        iso.explain(),
        "Compose project shop-refactor-nav · ports +100 (8080→8180, 9090→9190, 5432→5532) · \
         own containers and volumes · writes compose.koon.yaml and .env there"
    );
    let text = iso.override_text();
    assert!(
        text.starts_with("# koon isolation: project shop-refactor-nav, ports +100\n"),
        "{text}"
    );
    assert!(
        text.contains(
            "  api:\n    ports: !override\n      - \"8180:8080\"\n      - \"9190:9090\"\n"
        ),
        "{text}"
    );
    assert!(
        text.contains("  db:\n    ports: !override\n      - \"5532:5432\"\n"),
        "{text}"
    );
    assert!(
        !text.contains("worker"),
        "a service with no port keeps its definition"
    );
    assert!(
        plan(&Environment::default(), "x", 100).is_none(),
        "no Compose, nothing to isolate"
    );
    Ok(())
}

#[test]
fn applying_writes_in_the_worktree_and_keeps_the_override_out_of_git() -> anyhow::Result<()> {
    let parent = tempfile::tempdir()?;
    let root = parent.path().join("shop");
    std::fs::create_dir(&root)?;
    let git = |dir: &std::path::Path, args: &[&str]| {
        std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@e")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@e")
            .output()
    };
    git(&root, &["init", "-q", "-b", "main"])?;
    git(&root, &["commit", "-q", "--allow-empty", "-m", "init"])?;
    let tree = parent.path().join("shop-nav");
    koon_engine::worktree::add(&root, &tree, "koon/nav")?;
    let iso = plan(&env(), "shop-nav", 100).ok_or_else(|| anyhow::anyhow!("no plan"))?;
    assert_eq!(
        label(&tree, &env()).as_deref(),
        Some("shared Compose stack")
    );
    iso.apply(&tree)?;
    assert!(std::fs::read_to_string(tree.join(".env"))?.contains("COMPOSE_PROJECT_NAME=shop-nav"));
    assert_eq!(
        label(&tree, &env()).as_deref(),
        Some("isolated: shop-nav, ports +100")
    );
    let status = git(&tree, &["status", "--porcelain"])?;
    let status = String::from_utf8_lossy(&status.stdout);
    assert!(!status.contains(OVERRIDE), "kept out of Git: {status}");
    assert!(
        !status.contains(".env"),
        "a .env koon created is kept out of Git: {status}"
    );
    // Applying twice adds nothing twice.
    iso.apply(&tree)?;
    let env_text = std::fs::read_to_string(tree.join(".env"))?;
    assert_eq!(env_text.matches("COMPOSE_PROJECT_NAME").count(), 1);
    Ok(())
}

fn worktree(parent: &std::path::Path, name: &str) -> anyhow::Result<std::path::PathBuf> {
    let root = parent.join("shop");
    if !root.exists() {
        std::fs::create_dir(&root)?;
        let git = |args: &[&str]| {
            std::process::Command::new("git")
                .args(["-c", "user.email=t@t", "-c", "user.name=t"])
                .args(args)
                .current_dir(&root)
                .output()
        };
        git(&["init", "-q", "-b", "main"])?;
        git(&["commit", "-q", "--allow-empty", "-m", "init"])?;
    }
    let tree = parent.join(name);
    koon_engine::worktree::add(&root, &tree, &format!("koon/{name}"))?;
    Ok(tree)
}

#[test]
fn a_dot_env_that_names_another_project_is_refused_and_never_called_isolated() -> anyhow::Result<()>
{
    let parent = tempfile::tempdir()?;
    let tree = worktree(parent.path(), "shop-a")?;
    std::fs::write(tree.join(".env"), "COMPOSE_PROJECT_NAME=shop\nAPI_KEY=x\n")?;
    let iso = plan(&env(), "shop-a", 100).ok_or_else(|| anyhow::anyhow!("no plan"))?;
    let err = iso
        .apply(&tree)
        .err()
        .map(|e| format!("{e:#}"))
        .unwrap_or_default();
    assert!(
        err.contains("already sets COMPOSE_PROJECT_NAME=shop"),
        "{err}"
    );
    assert_eq!(
        label(&tree, &env()).as_deref(),
        Some("shared Compose stack"),
        "never claims isolation"
    );
    Ok(())
}

#[test]
fn a_new_worktree_takes_the_first_free_offset() -> anyhow::Result<()> {
    let dir = tempfile::tempdir()?;
    let marked = |name: &str, offset: u16| -> anyhow::Result<std::path::PathBuf> {
        let tree = dir.path().join(name);
        std::fs::create_dir_all(&tree)?;
        let iso = plan(&env(), name, offset).ok_or_else(|| anyhow::anyhow!("plan"))?;
        std::fs::write(tree.join(OVERRIDE), iso.override_text())?;
        Ok(tree)
    };
    let (main, a, b) = (
        dir.path().join("shop"),
        marked("shop-a", 100)?,
        marked("shop-b", 200)?,
    );
    assert_eq!(super::first_free(&[main.clone(), a, b.clone()]), 300);
    // A removed: its +100 is free again, and B keeps +200.
    assert_eq!(super::first_free(&[main, b]), 100);
    Ok(())
}
