//! Read-only Linux inputs. Writes are confined to the control module.
use std::{
    fs,
    io::Read,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};
pub const ACER: &str = "/sys/module/linuwu_sense/drivers/platform:acer-wmi/acer-wmi";
pub const FAN: &str = "nitro_sense/fan_speed";
pub const LIMIT: &str = "nitro_sense/battery_limiter";
pub const STATIC: &str = "four_zoned_kb/per_zone_mode";
pub const EFFECT: &str = "four_zoned_kb/four_zone_mode";
pub const PPD: [&str; 4] = [
    "org.freedesktop.UPower.PowerProfiles",
    "/org/freedesktop/UPower/PowerProfiles",
    "org.freedesktop.UPower.PowerProfiles",
    "ActiveProfile",
];
pub fn acer(file: &str) -> String {
    format!("{ACER}/{file}")
}
pub fn boot_time() -> Duration {
    let t = rustix::time::clock_gettime(rustix::time::ClockId::Boottime);
    Duration::new(t.tv_sec as u64, t.tv_nsec as u32)
}
pub trait Host {
    fn read(&self, path: &str) -> Option<String>;
    fn list(&self, path: &str) -> Vec<String>;
    fn run(&self, bin: &str, args: &[&str]) -> Result<String, String>;
    fn now(&self) -> Duration {
        boot_time()
    }
    fn num(&self, path: &str) -> Option<f64> {
        self.read(path)?
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite())
    }
    fn space(&self) -> Option<(f64, f64)> {
        None
    }
}
pub struct Linux;
impl Host for Linux {
    fn read(&self, path: &str) -> Option<String> {
        fs::read_to_string(path)
            .ok()
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty())
    }
    fn list(&self, path: &str) -> Vec<String> {
        let mut items: Vec<_> = fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().into_string().ok())
            .collect();
        items.sort();
        items
    }
    fn space(&self) -> Option<(f64, f64)> {
        let disk = rustix::fs::statvfs(std::env::var_os("HOME")?).ok()?;
        let unit = disk.f_frsize as f64 / 1073741824.;
        Some((
            disk.f_blocks.saturating_sub(disk.f_bfree) as f64 * unit,
            disk.f_blocks as f64 * unit,
        ))
    }
    fn run(&self, bin: &str, args: &[&str]) -> Result<String, String> {
        let path = match bin {
            "nvidia-smi" => "/usr/bin/nvidia-smi",
            "busctl" => "/usr/bin/busctl",
            "smartctl" if std::path::Path::new("/usr/sbin/smartctl").exists() => {
                "/usr/sbin/smartctl"
            }
            "smartctl" => "/usr/bin/smartctl",
            _ => return Err("Unknown utility".into()),
        };
        let mut child = Command::new(path)
            .args(args)
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("{bin}: {e}"))?;
        let out = child.stdout.take().ok_or("Missing output stream")?;
        let reader = thread::spawn(move || {
            let mut buf = String::new();
            out.take(4 * 1024 * 1024)
                .read_to_string(&mut buf)
                .map(|_| buf)
        });
        let start = Instant::now();
        loop {
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                let data = reader
                    .join()
                    .map_err(|_| "Output reader stopped")?
                    .map_err(|e| e.to_string())?;
                if status.success() || (bin == "smartctl" && !data.is_empty()) {
                    return Ok(data.trim().to_owned());
                }
                return Err(format!(
                    "{bin} failed ({status}). Check service availability and permissions."
                ));
            }
            if start.elapsed() >= Duration::from_millis(1800) {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{bin} timed out"));
            }
            thread::sleep(Duration::from_millis(12));
        }
    }
}
pub fn profile(h: &impl Host) -> Option<String> {
    let mut args = vec!["--system", "get-property"];
    args.extend(PPD);
    h.run("busctl", &args)
        .ok()?
        .split('"')
        .nth(1)
        .map(str::to_owned)
}

#[cfg(test)]
#[derive(Default)]
pub struct Fixture(pub std::collections::BTreeMap<String, String>);
#[cfg(test)]
impl Host for Fixture {
    fn read(&self, path: &str) -> Option<String> {
        self.0.get(path).cloned()
    }
    fn list(&self, path: &str) -> Vec<String> {
        self.0
            .keys()
            .filter_map(|key| {
                key.strip_prefix(&format!("{path}/"))?
                    .split('/')
                    .next()
                    .map(str::to_owned)
            })
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect()
    }
    fn run(&self, _: &str, _: &[&str]) -> Result<String, String> {
        Err("Unavailable".into())
    }
    fn now(&self) -> Duration {
        Duration::from_secs(12)
    }
}
