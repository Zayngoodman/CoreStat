//! Single writer for the two fans. The child owns the legacy-compatible lock
//! and restores firmware control if the monitoring loop exits or stalls.
use crate::{host::*, ownership::Ownership};
use std::{
    fs::{self, OpenOptions},
    io::{self, BufRead, Write},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
    time::Duration,
};

pub type Result<T> = std::result::Result<T, String>;
pub fn write_node(file: &str, value: &str) -> Result<()> {
    if !matches!(file, FAN | LIMIT | STATIC | EFFECT) {
        return Err("Unknown device control".into());
    }
    let mut f = OpenOptions::new()
        .write(true)
        .open(acer(file))
        .map_err(|e| format!("{file}: {e}"))?;
    f.write_all(value.as_bytes())
        .map_err(|e| format!("{file}: {e}"))
}
pub fn verify(want: &str, actual: Option<&str>) -> Result<()> {
    if actual == Some(want) {
        Ok(())
    } else {
        Err(format!(
            "Requested {want}, read back {}",
            actual.unwrap_or("unavailable")
        ))
    }
}
fn valid(value: &str) -> bool {
    value.split_once(',').is_some_and(|(a, b)| {
        [a, b]
            .into_iter()
            .all(|v| v.parse::<u8>().is_ok_and(|n| (30..=100).contains(&n)))
    })
}
const TIMEOUT: Duration = Duration::from_secs(10);
fn expired(last: Duration, now: Duration) -> bool {
    now.saturating_sub(last) >= TIMEOUT
}
fn apply(want: &str) -> Result<()> {
    write_node(FAN, want)?;
    verify(want, Linux.read(&acer(FAN)).as_deref())
}
pub fn child() -> Result<()> {
    let parent = rustix::process::getppid()
        .ok_or("Missing controller process")?
        .as_raw_pid();
    let executable = std::env::current_exe().map_err(|e| e.to_string())?;
    if fs::read_link(format!("/proc/{parent}/exe")).ok().as_ref() != Some(&executable) {
        return Err("The watchdog must be launched by CoreStat".into());
    }
    rustix::process::setsid().map_err(|e| e.to_string())?;
    let lock = Ownership::acquire()?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        for line in io::stdin()
            .lock()
            .lines()
            .map_while(std::result::Result::ok)
        {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let mut out = io::stdout().lock();
    writeln!(out, "OK").map_err(|e| e.to_string())?;
    supervise(
        || rx.recv_timeout(TIMEOUT).ok(),
        boot_time,
        || lock.owned(),
        || Linux.read(&acer(FAN)),
        apply,
        |response| writeln!(out, "{response}").is_ok(),
    )
}

// Both pipe loss and timeout yield None. Only reset when this guard has
// actually taken control and still holds the exclusive ownership lock.
fn supervise(
    mut receive: impl FnMut() -> Option<String>,
    mut time: impl FnMut() -> Duration,
    owned: impl Fn() -> bool,
    read: impl Fn() -> Option<String>,
    mut set: impl FnMut(&str) -> Result<()>,
    mut reply: impl FnMut(String) -> bool,
) -> Result<()> {
    let mut active = false;
    let mut last = time();
    while let Some(line) = receive() {
        let now = time();
        if !owned() || expired(last, now) || line == "exit" {
            break;
        }
        last = now;
        let result = if line == "idle" && !active {
            Ok(())
        } else if line == "0,0" {
            active = true;
            set("0,0").map(|_| active = false)
        } else if valid(&line) {
            let same = active && read().as_deref() == Some(line.as_str());
            active = true;
            if same { Ok(()) } else { set(&line) }
        } else {
            break;
        };
        if !reply(match result {
            Ok(()) => "OK".to_owned(),
            Err(e) => format!("Device error: {e}"),
        }) {
            break;
        }
    }
    if active && owned() {
        set("0,0")?
    }
    Ok(())
}
pub struct Guard {
    process: Child,
    input: ChildStdin,
    replies: Receiver<String>,
}
impl Guard {
    pub fn start() -> Result<Self> {
        let mut process = Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .arg("--fan-watchdog")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| e.to_string())?;
        let input = process.stdin.take().ok_or("No watchdog pipe")?;
        let output = process.stdout.take().ok_or("No watchdog feedback")?;
        let (tx, replies) = mpsc::channel();
        thread::spawn(move || {
            for line in io::BufReader::new(output)
                .lines()
                .map_while(std::result::Result::ok)
            {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let g = Self {
            process,
            input,
            replies,
        };
        g.ack()?;
        Ok(g)
    }
    fn ack(&self) -> Result<()> {
        match self.replies.recv_timeout(Duration::from_secs(2)) {
            Ok(s) if s == "OK" => Ok(()),
            Ok(s) => Err(s),
            Err(_) => {
                Err("Watchdog unavailable. Check the legacy controller and permissions.".into())
            }
        }
    }
    pub fn send(&mut self, value: &str) -> Result<()> {
        writeln!(self.input, "{value}").map_err(|e| e.to_string())?;
        self.ack()
    }
    pub fn alive(&mut self) -> bool {
        matches!(self.process.try_wait(), Ok(None))
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        let _ = writeln!(self.input, "exit");
        let _ = self.process.wait();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn timeout_and_validation() {
        assert!(expired(Duration::ZERO, Duration::from_secs(10)));
        assert!(!expired(Duration::ZERO, Duration::from_millis(9999)));
        assert!(!valid("20,90"));
        assert!(!valid("100,255"));
        assert!(valid("45,30"));
        assert!(verify("0,0", Some("60,45")).is_err());
    }

    #[test]
    fn pipe_loss_restores_only_active_sessions() {
        for (line, expected) in [("idle", vec![]), ("60,50", vec!["60,50", "0,0"])] {
            let mut requests = Some(line.to_string());
            let mut writes = Vec::new();
            supervise(
                || requests.take(),
                || Duration::ZERO,
                || true,
                || None,
                |v| {
                    writes.push(v.to_string());
                    Ok(())
                },
                |_| true,
            )
            .unwrap();
            assert_eq!(writes, expected);
        }
    }
    #[test]
    fn suspend_gap_cancels_queued_command() {
        let mut times = [0, 1, 13].into_iter();
        let mut writes = Vec::new();
        supervise(
            || Some("70,80".to_owned()),
            || Duration::from_secs(times.next().unwrap()),
            || true,
            || None,
            |v| {
                writes.push(v.to_owned());
                Ok(())
            },
            |_| true,
        )
        .unwrap();
        assert_eq!(writes, ["70,80", "0,0"]);
    }
}
