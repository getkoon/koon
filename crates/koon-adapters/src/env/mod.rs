//! Auto Detect: how a project boots, read from its files — mise, Docker Compose, Dev
//! Containers, Procfile, process-compose, justfile, Taskfile, Makefile, package.json.
//! Detection never runs anything: each command is shown with its source and exact line.

mod compose;
pub mod doctor;
pub mod isolation;
pub mod radar;
pub mod resources;

use std::path::Path;

/// What a project command is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Purpose {
    Start,
    Migrate,
    Seed,
    Open,
    Stop,
}

impl Purpose {
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Start development environment",
            Self::Migrate => "Run database migrations",
            Self::Seed => "Seed the database",
            Self::Open => "Open application in browser",
            Self::Stop => "Stop development environment",
        }
    }
}

/// Target names that mean a purpose, in every task runner.
const NAMES: [(&str, Purpose); 14] = [
    ("dev", Purpose::Start),
    ("start", Purpose::Start),
    ("up", Purpose::Start),
    ("serve", Purpose::Start),
    ("migrate", Purpose::Migrate),
    ("db:migrate", Purpose::Migrate),
    ("db-migrate", Purpose::Migrate),
    ("migrations", Purpose::Migrate),
    ("seed", Purpose::Seed),
    ("db:seed", Purpose::Seed),
    ("open", Purpose::Open),
    ("browse", Purpose::Open),
    ("down", Purpose::Stop),
    ("stop", Purpose::Stop),
];

/// A command of the project, as its people run it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub purpose: Purpose,
    pub command: String,
    /// The file it was read from: `justfile`, `docker-compose.yml`…
    pub source: String,
}

/// What runs a service, known from the file it was read in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runner {
    Compose,
    ProcessCompose,
    Procfile,
}

/// A service the project runs while developing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    pub name: String,
    /// Host ports it publishes (`8080` from `8080:80`).
    pub ports: Vec<u16>,
    pub source: String,
    pub runner: Runner,
}

/// What was last observed of the environment — states, heavy processes, what the
/// machine lacks. Facts read from the machine, not from the store: they live in the
/// tab's state and survive reloads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Live {
    pub services: Vec<radar::Observed>,
    pub heavy: Vec<resources::Heavy>,
    pub doctor: Vec<doctor::Finding>,
}

/// Everything detected; empty when the project declares nothing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Environment {
    pub commands: Vec<Command>,
    pub services: Vec<Service>,
    /// The files read, for "detected from …".
    pub sources: Vec<String>,
}

/// Reads the project's files at `root`; never runs anything.
pub fn detect(root: &Path) -> Environment {
    let mut env = Environment::default();
    // Entry points first: the first command of a purpose wins.
    from_runners(&mut env, root);
    from_stacks(&mut env, root);
    env.open_from_ports();
    env.commands.sort_by_key(|c| c.purpose);
    env
}

/// Targets of the project's runners that mean starting, migrating, seeding…
fn from_runners(env: &mut Environment, root: &Path) {
    let runners = [
        koon_engine::targets::mise(root),
        koon_engine::targets::just(root),
        koon_engine::targets::task(root),
        koon_engine::targets::make(root),
        koon_engine::targets::node(root),
    ];
    for runner in runners.into_iter().flatten() {
        let found = runner
            .targets
            .into_iter()
            .filter_map(|t| Some((purpose_of(&t.name)?, t.command)))
            .collect();
        env.add(runner.file, found);
    }
}

/// The stacks that run services: Compose, process-compose, Procfile, Dev Containers.
fn from_stacks(env: &mut Environment, root: &Path) {
    let read = |name: &str| std::fs::read_to_string(root.join(name)).ok();
    let first = |names: &[&'static str]| names.iter().find_map(|n| Some((*n, read(n)?)));
    let start = |command: &str| vec![(Purpose::Start, command.to_string())];
    let compose = [
        "compose.yaml",
        "compose.yml",
        "docker-compose.yml",
        "docker-compose.yaml",
    ];
    if let Some((file, text)) = first(&compose) {
        env.services_from(file, Runner::Compose, compose::services(&text));
        let stop = (Purpose::Stop, "docker compose down".to_string());
        env.add(file, [start("docker compose up -d"), vec![stop]].concat());
    }
    if let Some((file, text)) = first(&["process-compose.yaml", "process-compose.yml"]) {
        env.services_from(file, Runner::ProcessCompose, compose::processes(&text));
        env.add(file, start("process-compose up"));
    }
    if let Some(text) = read("Procfile") {
        env.services_from("Procfile", Runner::Procfile, procfile(&text));
        env.add("Procfile", start("foreman start"));
    }
    if root.join(".devcontainer/devcontainer.json").is_file() {
        let file = ".devcontainer/devcontainer.json";
        env.add(file, start("devcontainer up --workspace-folder ."));
    }
}

impl Environment {
    fn add(&mut self, source: &str, found: Vec<(Purpose, String)>) {
        if !self.sources.iter().any(|s| s == source) {
            self.sources.push(source.to_string());
        }
        for (purpose, command) in found {
            if !self.commands.iter().any(|c| c.purpose == purpose) {
                self.commands.push(Command {
                    purpose,
                    command,
                    source: source.to_string(),
                });
            }
        }
    }

    fn services_from(&mut self, source: &str, runner: Runner, found: Vec<(String, Vec<u16>)>) {
        self.services
            .extend(found.into_iter().map(|(name, ports)| Service {
                name,
                ports,
                source: source.to_string(),
                runner,
            }));
    }

    /// No `open` target: the first published port is the application.
    fn open_from_ports(&mut self) {
        if self.commands.iter().any(|c| c.purpose == Purpose::Open) {
            return;
        }
        if let Some((service, port)) = self
            .services
            .iter()
            .find_map(|s| Some((s, *s.ports.first()?)))
        {
            self.commands.push(Command {
                purpose: Purpose::Open,
                command: format!("open http://localhost:{port}"),
                source: format!("{} ({})", service.source, service.name),
            });
        }
    }

    pub fn is_empty(&self) -> bool {
        self.commands.is_empty() && self.services.is_empty()
    }
}

/// What `koon env` prints.
pub fn report(env: &Environment) -> String {
    if env.is_empty() {
        return "Nothing declared: koon reads mise.toml, compose files, .devcontainer, Procfile, \
                process-compose, justfile, Taskfile, Makefile and package.json.\n"
            .to_string();
    }
    let mut out = format!("Read from {} (nothing was run)\n", env.sources.join(", "));
    if !env.commands.is_empty() {
        out.push_str("\nProject commands\n");
    }
    for c in &env.commands {
        out.push_str(&format!(
            "  {:<32}{}  · {}\n",
            c.purpose.label(),
            c.command,
            c.source
        ));
    }
    if !env.services.is_empty() {
        out.push_str("\nDevelopment services\n");
    }
    for s in &env.services {
        let ports: Vec<String> = s.ports.iter().map(|p| format!("localhost:{p}")).collect();
        out.push_str(&format!(
            "  {:<20}{:<24}· {}\n",
            s.name,
            ports.join(", "),
            s.source
        ));
    }
    out
}

/// A service or process name as Docker accepts it (`[a-zA-Z0-9][a-zA-Z0-9_.-]*`):
/// anything else is not a service koon will name in a command.
pub fn valid_name(name: &str) -> bool {
    let mut chars = name.chars();
    chars.next().is_some_and(|c| c.is_ascii_alphanumeric())
        && chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-'))
}

fn purpose_of(name: &str) -> Option<Purpose> {
    NAMES.iter().find(|(n, _)| *n == name).map(|(_, p)| *p)
}

/// `web: bundle exec puma` → the `web` process (its port is not declared).
fn procfile(text: &str) -> Vec<(String, Vec<u16>)> {
    text.lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .filter_map(|l| l.split_once(':'))
        .map(|(name, _)| (name.trim().to_string(), Vec::new()))
        .filter(|(name, _)| valid_name(name))
        .collect()
}

#[cfg(test)]
mod tests;
