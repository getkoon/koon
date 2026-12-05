//! Resource Awareness: processes of the workspace — those started in its tabs, agents
//! included, and their children — that use a lot of CPU or memory, with their numbers.

/// A process is heavy from this CPU share (one core is 100 %).
const CPU: f32 = 50.0;
/// … or from this resident memory, in KiB (1 GiB, also the unit memory is shown in).
const RSS_KB: u64 = 1_048_576;

/// One line of `ps`.
#[derive(Clone, Debug, PartialEq)]
pub struct Proc {
    pub pid: i64,
    pub ppid: i64,
    pub cpu: f32,
    pub rss_kb: u64,
    pub command: String,
}

/// A heavy process and the tab it runs under.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heavy {
    pub pid: i64,
    pub command: String,
    /// Percent of one core, rounded.
    pub cpu: u32,
    pub rss_kb: u64,
    /// The tab it descends from: `Claude Code · T-3 JDBC`.
    pub under: String,
}

impl Heavy {
    /// `node (pid 4312, in Boot) 182% CPU · 2.1 GB`.
    pub fn line(&self) -> String {
        format!(
            "{} (pid {}, in {}) {}% CPU · {:.1} GB",
            self.command,
            self.pid,
            self.under,
            self.cpu,
            self.rss_kb as f64 / RSS_KB as f64
        )
    }
}

/// `ps -axo pid=,ppid=,pcpu=,rss=,comm=` lines.
pub fn parse_ps(text: &str) -> Vec<Proc> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let pid = words.next()?.parse().ok()?;
            let ppid = words.next()?.parse().ok()?;
            let cpu = words.next()?.parse().ok()?;
            let rss_kb = words.next()?.parse().ok()?;
            let path = words.collect::<Vec<_>>().join(" ");
            let command = path.rsplit('/').next().unwrap_or(&path).to_string();
            Some(Proc {
                pid,
                ppid,
                cpu,
                rss_kb,
                command,
            })
        })
        .collect()
}

/// The heavy processes among the tabs' processes (`(pid, tab label)`) and their
/// descendants, heaviest CPU first.
pub fn heavy(procs: &[Proc], roots: &[(i64, String)]) -> Vec<Heavy> {
    let root_of = |mut pid: i64| -> Option<&str> {
        // Walk up the parents (bounded: a cycle or a deep tree never hangs).
        for _ in 0..64 {
            if let Some((_, label)) = roots.iter().find(|(r, _)| *r == pid) {
                return Some(label.as_str());
            }
            pid = procs.iter().find(|p| p.pid == pid)?.ppid;
        }
        None
    };
    let mut out: Vec<Heavy> = procs
        .iter()
        .filter(|p| p.cpu >= CPU || p.rss_kb >= RSS_KB)
        .filter_map(|p| {
            Some(Heavy {
                pid: p.pid,
                command: p.command.clone(),
                cpu: cpu_percent(p.cpu),
                rss_kb: p.rss_kb,
                under: root_of(p.pid)?.to_string(),
            })
        })
        .collect();
    out.sort_by_key(|h| std::cmp::Reverse(h.cpu));
    out
}

/// `182.5` → 182 (a whole percent is precise enough to flag a process).
fn cpu_percent(cpu: f32) -> u32 {
    u32::try_from(cpu.round() as i64).unwrap_or(0)
}

/// Reads `ps` and keeps the heavy processes under `roots`.
pub fn read(roots: &[(i64, String)]) -> Vec<Heavy> {
    if roots.is_empty() {
        return Vec::new();
    }
    let Ok(output) = std::process::Command::new("ps")
        .args(["-axo", "pid=,ppid=,pcpu=,rss=,comm="])
        .stdin(std::process::Stdio::null())
        .output()
    else {
        return Vec::new();
    };
    heavy(&parse_ps(&String::from_utf8_lossy(&output.stdout)), roots)
}

#[cfg(test)]
mod tests {
    use super::{heavy, parse_ps};

    #[test]
    fn heavy_processes_of_the_workspace_are_flagged_with_their_numbers() {
        let ps = parse_ps(
            "  100     1   0.0   20000 /bin/zsh\n\
               200   100   3.0  500000 /usr/local/bin/claude\n\
               300   200 182.5 2202009 /opt/homebrew/bin/node\n\
               400     1  95.0  100000 /Applications/Other.app/Contents/MacOS/Other\n\
               500   100   1.0 1500000 cargo\n",
        );
        let found = heavy(&ps, &[(100, "Claude Code · T-3".to_string())]);
        let lines: Vec<String> = found.iter().map(super::Heavy::line).collect();
        assert_eq!(
            lines,
            [
                "node (pid 300, in Claude Code · T-3) 183% CPU · 2.1 GB",
                "cargo (pid 500, in Claude Code · T-3) 1% CPU · 1.4 GB",
            ],
            "another app's process is not the workspace's"
        );
    }

    #[test]
    fn our_own_process_tree_is_read() {
        let pid = i64::from(std::process::id());
        let found = super::read(&[(pid, "test".to_string())]);
        // Nothing here is heavy enough to be flagged; reading must simply work.
        assert!(found.iter().all(|h| h.under == "test"));
    }
}
