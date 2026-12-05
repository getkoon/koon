//! Service Radar: what runs, from observed facts only — a container's state and health
//! (`docker compose ps`), a port that answers — and Unknown when nothing can be observed.

use std::path::Path;
use std::time::Duration;

use super::{Environment, Service};

/// How long a local port may take to answer.
const PROBE: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Health {
    /// The container reports healthy.
    Healthy,
    /// Running: the container runs (no health check) or a port answers.
    Running,
    /// Starting, per its health check.
    Starting,
    Unhealthy,
    /// The container exists and is not running.
    Stopped,
    /// Its declared ports do not answer.
    NotAnswering,
    Unknown,
}

impl Health {
    pub fn word(self) -> &'static str {
        match self {
            Self::Healthy => "Healthy",
            Self::Running => "Running",
            Self::Starting => "Starting",
            Self::Unhealthy => "Unhealthy",
            Self::Stopped => "Stopped",
            Self::NotAnswering => "Not answering",
            Self::Unknown => "Unknown",
        }
    }

    pub fn up(self) -> bool {
        matches!(self, Self::Healthy | Self::Running | Self::Starting)
    }
}

/// A service's state and the fact it rests on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Observed {
    pub name: String,
    pub health: Health,
    /// `container healthy`, `port 8080 answers`, `nothing observable`.
    pub how: String,
}

/// One read of the radar; the doctor only when it was asked (it runs each tool).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reading {
    pub services: Vec<Observed>,
    /// Heavy processes under the workspace's tabs (Resource Awareness).
    pub heavy: Vec<super::resources::Heavy>,
    pub doctor: Option<Vec<super::doctor::Finding>>,
}

/// One container, as `docker compose ps` reports it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Container {
    pub service: String,
    pub state: String,
    pub health: String,
}

/// Reads the radar of `env` at `root` (blocking: run it on a thread).
pub fn read(root: &Path, env: &Environment) -> Vec<Observed> {
    let composed = env.services.iter().any(is_compose);
    let containers = if composed { compose_ps(root) } else { None };
    env.services
        .iter()
        .map(|s| judge(s, containers.as_deref(), &answers))
        .collect()
}

/// The state of one service from what was observed.
pub fn judge(
    service: &Service,
    containers: Option<&[Container]>,
    answers: &dyn Fn(u16) -> bool,
) -> Observed {
    let observed = |health: Health, how: String| Observed {
        name: service.name.clone(),
        health,
        how,
    };
    if is_compose(service)
        && let Some(containers) = containers
    {
        return match containers.iter().find(|c| c.service == service.name) {
            Some(c) => {
                let health = match (c.state.as_str(), c.health.as_str()) {
                    ("running", "healthy") => Health::Healthy,
                    ("running", "unhealthy") => Health::Unhealthy,
                    ("running", "starting") => Health::Starting,
                    ("running", _) => Health::Running,
                    _ => Health::Stopped,
                };
                let detail = if c.health.is_empty() {
                    &c.state
                } else {
                    &c.health
                };
                observed(health, format!("container {detail}"))
            }
            None => observed(Health::Stopped, "no container".into()),
        };
    }
    if let Some(port) = service.ports.iter().copied().find(|p| answers(*p)) {
        return observed(Health::Running, format!("port {port} answers"));
    }
    match service.ports.first() {
        Some(port) => observed(Health::NotAnswering, format!("port {port} does not answer")),
        None => observed(Health::Unknown, "nothing observable".into()),
    }
}

fn is_compose(service: &Service) -> bool {
    service.runner == super::Runner::Compose
}

/// Whether something listens on a local port.
pub fn answers(port: u16) -> bool {
    let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    std::net::TcpStream::connect_timeout(&address, PROBE).is_ok()
}

/// `docker compose ps --all --format json`; `None` when Docker cannot say.
fn compose_ps(root: &Path) -> Option<Vec<Container>> {
    let output = std::process::Command::new("docker")
        .args(["compose", "ps", "--all", "--format", "json"])
        .current_dir(root)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| containers(&String::from_utf8_lossy(&output.stdout)))
}

/// One JSON object per line (Compose v2.21+) or one array (older versions).
pub fn containers(text: &str) -> Vec<Container> {
    let values: Vec<serde_json::Value> = match serde_json::from_str::<serde_json::Value>(text) {
        Ok(serde_json::Value::Array(items)) => items,
        _ => text
            .lines()
            .filter_map(|l| serde_json::from_str(l).ok())
            .collect(),
    };
    let field = |v: &serde_json::Value, key: &str| {
        v.get(key)
            .and_then(serde_json::Value::as_str)
            .unwrap_or_default()
            .to_lowercase()
    };
    values
        .iter()
        .map(|v| Container {
            service: v
                .get("Service")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_default()
                .to_string(),
            state: field(v, "State"),
            health: field(v, "Health"),
        })
        .collect()
}

/// How to follow a service's logs, when its runner can say.
pub fn logs_command(service: &Service) -> Option<String> {
    if is_compose(service) {
        return Some(format!(
            "docker compose logs -f --tail 200 {}",
            koon_engine::quote::shell(&service.name)
        ));
    }
    (service.runner == super::Runner::ProcessCompose).then(|| {
        format!(
            "process-compose process logs {} --follow",
            koon_engine::quote::shell(&service.name)
        )
    })
}

/// How to restart a service, when its runner can.
pub fn restart_command(service: &Service) -> Option<String> {
    if is_compose(service) {
        return Some(format!(
            "docker compose restart {}",
            koon_engine::quote::shell(&service.name)
        ));
    }
    (service.runner == super::Runner::ProcessCompose).then(|| {
        format!(
            "process-compose process restart {}",
            koon_engine::quote::shell(&service.name)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{Container, Health, containers, judge, logs_command, restart_command};
    use crate::env::Service;

    fn service(name: &str, ports: &[u16], source: &str) -> Service {
        let runner = match source {
            "Procfile" => crate::env::Runner::Procfile,
            s if s.starts_with("process-compose") => crate::env::Runner::ProcessCompose,
            _ => crate::env::Runner::Compose,
        };
        Service {
            runner,
            name: name.into(),
            ports: ports.to_vec(),
            source: source.into(),
        }
    }

    #[test]
    fn states_come_from_containers_and_ports_or_are_unknown() {
        let ps = containers(
            "{\"Service\":\"api\",\"State\":\"running\",\"Health\":\"healthy\"}\n\
             {\"Service\":\"db\",\"State\":\"exited\",\"Health\":\"\"}\n",
        );
        let none = |_: u16| false;
        let api = service("api", &[8080], "docker-compose.yml");
        let db = service("db", &[5432], "docker-compose.yml");
        let gone = service("cache", &[], "docker-compose.yml");
        let health = |s: &Service, c: Option<&[Container]>, a: &dyn Fn(u16) -> bool| judge(s, c, a);
        assert_eq!(health(&api, Some(&ps), &none).health, Health::Healthy);
        assert_eq!(health(&db, Some(&ps), &none).health, Health::Stopped);
        assert_eq!(health(&gone, Some(&ps), &none).health, Health::Stopped);
        // Docker could not say: the port is asked.
        let web = health(&api, None, &|p| p == 8080);
        assert_eq!(
            (web.health, web.how.as_str()),
            (Health::Running, "port 8080 answers")
        );
        assert_eq!(health(&api, None, &none).health, Health::NotAnswering);
        let worker = health(&service("worker", &[], "Procfile"), None, &none);
        assert_eq!(
            (worker.health, worker.how.as_str()),
            (Health::Unknown, "nothing observable")
        );
    }

    #[test]
    fn older_compose_prints_an_array() {
        let ps = containers("[{\"Service\":\"api\",\"State\":\"running\",\"Health\":\"\"}]");
        assert_eq!(ps.len(), 1);
        assert_eq!(ps[0].state, "running");
    }

    #[test]
    fn logs_and_restart_follow_the_runner() {
        let api = service("api", &[], "docker-compose.yml");
        let proc = service("web", &[], "process-compose.yaml");
        let foreman = service("worker", &[], "Procfile");
        assert_eq!(
            logs_command(&api).as_deref(),
            Some("docker compose logs -f --tail 200 'api'")
        );
        assert_eq!(
            restart_command(&proc).as_deref(),
            Some("process-compose process restart 'web'")
        );
        assert_eq!(logs_command(&foreman), None);
    }

    #[test]
    fn a_listening_port_answers() -> anyhow::Result<()> {
        let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
        let port = listener.local_addr()?.port();
        assert!(super::answers(port));
        drop(listener);
        Ok(())
    }
}
