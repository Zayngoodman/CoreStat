use crate::host::{Host, Linux};
use std::{
    fs::{self, File},
    io,
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
};

pub struct Instance {
    socket: UnixListener,
    path: PathBuf,
    _lock: File,
}
impl Instance {
    pub fn claim() -> io::Result<Option<Self>> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .ok_or_else(|| {
                io::Error::other("Start in your desktop session with XDG_RUNTIME_DIR set")
            })?;
        let meta = runtime.metadata()?;
        if meta.uid() != rustix::process::getuid().as_raw() || meta.mode() & 0o077 != 0 {
            return Err(io::Error::other(
                "Expected a private user runtime directory",
            ));
        }
        let lock = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(runtime.join("corestat.lock"))?;
        let path = runtime.join("corestat.sock");
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                UnixStream::connect(path)?;
                println!(
                    "Showing the running CoreStat instance. Quit it to change startup options."
                );
                return Ok(None);
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(e),
        }
        if path.exists() {
            fs::remove_file(&path)?
        }
        let socket = UnixListener::bind(&path)?;
        socket.set_nonblocking(true)?;
        Ok(Some(Self {
            socket,
            path,
            _lock: lock,
        }))
    }
    pub fn requested(&self) -> bool {
        self.socket.accept().is_ok()
    }
}
impl Drop for Instance {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

pub fn tray_host() -> bool {
    Linux
        .run(
            "busctl",
            &[
                "--user",
                "get-property",
                "org.kde.StatusNotifierWatcher",
                "/StatusNotifierWatcher",
                "org.kde.StatusNotifierWatcher",
                "IsStatusNotifierHostRegistered",
            ],
        )
        .is_ok_and(|v| v == "b true")
}
pub fn config() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
}
pub fn legacy_curve() -> bool {
    config()
        .and_then(|p| fs::read_to_string(p.join("NitroPanel/NitroPanel.conf")).ok())
        .is_some_and(|s| {
            s.lines()
                .any(|l| matches!(l.trim(), "kurva=true" | "kurva=1"))
        })
}
pub fn enabled() -> bool {
    config().is_some_and(|p| p.join("autostart/corestat-rust.desktop").exists())
}
pub fn toggle() -> io::Result<bool> {
    let dir = config()
        .ok_or_else(|| io::Error::other("No configuration directory"))?
        .join("autostart");
    let file = dir.join("corestat-rust.desktop");
    if file.exists() {
        fs::remove_file(file)?;
        return Ok(false);
    }
    if dir.join("nitropanel.desktop").exists() {
        return Err(io::Error::other("Disable legacy autostart first"));
    }
    fs::create_dir_all(&dir)?;
    let exe = std::env::current_exe()?;
    let path = exe
        .to_str()
        .filter(|s| !s.contains(['\n', '\r', '"', '`', '$', '\\', '%']))
        .ok_or_else(|| io::Error::other("Move CoreStat to a simple path first"))?;
    let text = format!(
        "[Desktop Entry]\nName=CoreStat\nType=Application\nExec=\"{path}\" --tray --read-only\nIcon=corestat\nTerminal=false\n"
    );
    use std::io::Write;
    File::create_new(file)?.write_all(text.as_bytes())?;
    Ok(true)
}

fn display_name(user: Option<&str>, login: Option<&str>, host: Option<&str>) -> String {
    [user, login, host]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|v| !v.is_empty() && !v.chars().any(char::is_control))
        .unwrap_or_default()
        .to_owned()
}

/// Resolve the greeting on every launch, without saving an account or device name.
pub fn greeting_name() -> String {
    let user = std::env::var("USER").ok();
    let login = std::env::var("LOGNAME").ok();
    let name = display_name(user.as_deref(), login.as_deref(), None);
    if name.is_empty() {
        return display_name(
            None,
            None,
            Linux.read("/proc/sys/kernel/hostname").as_deref(),
        );
    }
    name
}

#[cfg(test)]
mod tests {
    use super::display_name;

    #[test]
    fn greeting_uses_session_then_host() {
        assert_eq!(
            display_name(Some("Casey"), Some("other"), Some("desktop")),
            "Casey"
        );
        assert_eq!(display_name(Some("  "), Some("Sam"), Some("pc")), "Sam");
        assert_eq!(display_name(None, None, Some("laptop-3\n")), "laptop-3");
        assert_eq!(display_name(Some("bad\nname"), None, None), "");
    }
}
