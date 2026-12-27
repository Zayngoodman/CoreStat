//! Cooperate with the original Python panel's QLockFile. Keep an exclusive
//! flock for the guard's lifetime, including while refreshing a stale record.
use crate::host::{Host, Linux};
use rustix::{
    fs::OFlags,
    io::Errno,
    process::{self, Pid},
};
use std::{
    fs::{self, File, Metadata, OpenOptions, TryLockError},
    io::{self, ErrorKind},
    os::unix::{
        fs::{FileExt, FileTypeExt, MetadataExt, OpenOptionsExt},
        net::UnixStream,
    },
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, String>;
const UNKNOWN: &str = "Unverified controller lock. Keep read-only mode. Run corestat --check-lock.";
const MAX_SIZE: u64 = 4096;

fn uid() -> u32 {
    process::getuid().as_raw()
}
fn path() -> PathBuf {
    format!("/tmp/nitropanel-{}.lock", uid()).into()
}
fn host() -> Result<String> {
    Linux
        .read("/proc/sys/kernel/hostname")
        .ok_or_else(|| "Local hostname unavailable".to_string())
}
fn safe(m: &Metadata) -> bool {
    m.is_file()
        && m.uid() == uid()
        && m.nlink() == 1
        && m.mode() & 0o022 == 0
        && m.len() <= MAX_SIZE
}
fn same(path: &Path, fd: &File) -> bool {
    let (Ok(a), Ok(b)) = (path.symlink_metadata(), fd.metadata()) else {
        return false;
    };
    safe(&a) && safe(&b) && a.ino() == b.ino() && a.dev() == b.dev()
}
fn python(name: &str) -> bool {
    name.strip_prefix("python")
        .is_some_and(|s| s.chars().all(|c| c.is_ascii_digit() || c == '.'))
}
fn nofollow() -> i32 {
    (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits() as i32
}

struct Record {
    pid: Pid,
    app: String,
}
impl Record {
    fn read(file: &File) -> Result<Self> {
        let len = file.metadata().map_err(|_| UNKNOWN)?.len();
        if !(1..=MAX_SIZE).contains(&len) {
            return Err(UNKNOWN.into());
        }
        let mut buf = vec![0; len as usize];
        file.read_exact_at(&mut buf, 0).map_err(|_| UNKNOWN)?;
        let text = std::str::from_utf8(&buf).map_err(|_| UNKNOWN)?;
        let parts: Vec<_> = text.lines().collect();
        if !(3..=5).contains(&parts.len()) || parts[2] != host()? {
            return Err(UNKNOWN.into());
        }
        if let Some(id) = parts.get(3).filter(|s| !s.is_empty())
            && Linux.read("/etc/machine-id").as_deref() != Some(*id)
        {
            return Err(UNKNOWN.into());
        }
        let raw = parts[0]
            .parse::<i32>()
            .ok()
            .filter(|p| *p > 0)
            .ok_or(UNKNOWN)?;
        let pid = Pid::from_raw(raw).ok_or(UNKNOWN)?;
        let app = Path::new(parts[1])
            .file_name()
            .and_then(|p| p.to_str())
            .ok_or(UNKNOWN)?;
        if !python(app) && app != "corestat" {
            return Err(UNKNOWN.into());
        }
        Ok(Self {
            pid,
            app: app.into(),
        })
    }
    fn live(&self) -> Result<bool> {
        match process::test_kill_process(self.pid) {
            Ok(()) => Ok(true),
            Err(Errno::SRCH) => Ok(false),
            Err(_) => Err(UNKNOWN.into()),
        }
    }
    fn busy(&self) -> String {
        let n = self.pid.as_raw_pid();
        if python(&self.app) {
            format!(
                "Busy: Python lock (PID {n}). Quit the old panel from the tray or run corestat --show-legacy."
            )
        } else {
            format!("Busy: CoreStat guard (PID {n}). Quit the other CoreStat session first.")
        }
    }
}

// Inspecting a file never creates it. Reopen with write access only for
// an explicit controls session. Reject symbolic links and special files.
fn existing(path: &Path, write: bool) -> Result<File> {
    let m = path.symlink_metadata().map_err(|_| UNKNOWN)?;
    if !safe(&m) {
        return Err(UNKNOWN.into());
    }
    let f = OpenOptions::new()
        .read(true)
        .write(write)
        .custom_flags(nofollow())
        .open(path)
        .map_err(|e| format!("Cannot open controller lock ({e})"))?;
    if !same(path, &f) {
        return Err(UNKNOWN.into());
    }
    Ok(f)
}
fn abandoned(path: &Path, write: bool) -> Result<(File, Record)> {
    let f = existing(path, write)?;
    let record = Record::read(&f)?;
    if record.live()? {
        return Err(record.busy());
    }
    match f.try_lock() {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            return Err("Busy: a controller still holds the system lock.".into());
        }
        Err(TryLockError::Error(e)) => return Err(format!("Cannot verify system lock ({e})")),
    }
    // The owner may have changed between reading the PID and obtaining flock.
    let again = Record::read(&f)?;
    if again.pid != record.pid || again.app != record.app || again.live()? || !same(path, &f) {
        return Err(UNKNOWN.into());
    }
    Ok((f, again))
}
fn inspect(p: &Path) -> String {
    match p.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => "Free: no controller lock.".into(),
        Err(e) => format!("Cannot inspect controller lock ({e})"),
        Ok(_) => match abandoned(p, false) {
            Ok((_, r)) => format!(
                "Stale: {} PID {} is gone. --enable-controls will recheck before recovery.",
                r.app,
                r.pid.as_raw_pid()
            ),
            Err(e) => e.replace(
                " Run corestat --check-lock.",
                " The owner could not be verified safely.",
            ),
        },
    }
}
pub fn report() {
    println!("{}\n{}", path().display(), inspect(&path()));
    if crate::desktop::config().is_some_and(|p| p.join("autostart/nitropanel.desktop").is_file()) {
        println!("Legacy autostart entry found. Review NitroPanel in KDE Autostart.");
    }
}
pub fn show_legacy() -> Result<()> {
    let f = existing(&path(), false)?;
    let r = Record::read(&f)?;
    if !python(&r.app) || !r.live()? || !same(&path(), &f) {
        return Err("No confirmed running Python panel.".into());
    }
    let socket = format!("/tmp/nitropanel-{}", uid());
    let m = fs::symlink_metadata(&socket)
        .map_err(|_| "Legacy window socket unavailable. Check the system tray.")?;
    if !m.file_type().is_socket() || m.uid() != uid() {
        return Err(UNKNOWN.into());
    }
    // The old panel's QLocalServer raises its window upon connection.
    UnixStream::connect(socket).map_err(|e| format!("Cannot reach the old panel ({e})"))?;
    println!("Requested the old panel window. Select Quit in its system tray menu.");
    Ok(())
}

pub struct Ownership {
    path: PathBuf,
    file: File,
}
impl Ownership {
    pub fn acquire() -> Result<Self> {
        Self::at(path())
    }
    fn at(path: PathBuf) -> Result<Self> {
        let hostname = host()?;
        let file = match OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(nofollow())
            .open(&path)
        {
            Ok(f) => {
                f.try_lock()
                    .map_err(|e| format!("Cannot hold the system lock ({e})"))?;
                f
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => abandoned(&path, true)?.0,
            Err(e) => return Err(format!("Cannot create controller lock ({e})")),
        };
        if !same(&path, &file) {
            return Err(UNKNOWN.into());
        }
        let owner = Self { path, file };
        let executable = std::env::current_exe().map_err(|e| e.to_string())?;
        let name = executable
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("corestat");
        let content = format!("{}\n{name}\n{hostname}\n", std::process::id());
        owner
            .file
            .write_all_at(content.as_bytes(), 0)
            .and_then(|_| owner.file.set_len(content.len() as u64))
            .map_err(|e| e.to_string())?;
        if !owner.owned() {
            return Err(UNKNOWN.into());
        }
        Ok(owner)
    }
    pub fn owned(&self) -> bool {
        same(&self.path, &self.file)
    }
}
impl Drop for Ownership {
    fn drop(&mut self) {
        if self.owned() {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{DirBuilderExt, symlink};
    struct Fixture(PathBuf);
    impl Fixture {
        fn new(tag: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("corestat-{}-{tag}", std::process::id()));
            fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
            Self(dir)
        }
        fn path(&self) -> PathBuf {
            self.0.join("panel.lock")
        }
        fn set(&self, content: &str) {
            fs::write(self.path(), content).unwrap()
        }
        fn stale(&self) {
            self.set(&format!(
                "2147483646\npython3.14\n{}\n{}\nboot-id\n",
                host().unwrap(),
                Linux.read("/etc/machine-id").unwrap_or_default()
            ))
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn live_python_lock_is_preserved() {
        let f = Fixture::new("live");
        let data = format!("{}\npython3\n{}\n", std::process::id(), host().unwrap());
        f.set(&data);
        assert!(inspect(&f.path()).starts_with("Busy: Python"));
        assert!(Ownership::at(f.path()).is_err());
        assert_eq!(fs::read_to_string(f.path()).unwrap(), data);
    }
    #[test]
    fn abandoned_qt_lock_is_adopted_in_place() {
        let f = Fixture::new("stale");
        f.stale();
        let before = fs::read(f.path()).unwrap();
        assert!(inspect(&f.path()).starts_with("Stale:"));
        assert_eq!(fs::read(f.path()).unwrap(), before);
        let ino = f.path().metadata().unwrap().ino();
        let lock = Ownership::at(f.path()).unwrap();
        assert!(lock.owned());
        assert_eq!(f.path().metadata().unwrap().ino(), ino);
        assert!(File::open(f.path()).unwrap().try_lock().is_err());
        assert!(Ownership::at(f.path()).is_err());
        drop(lock);
        assert!(!f.path().exists());
    }
    #[test]
    fn active_native_lock_wins_over_dead_pid() {
        let f = Fixture::new("held");
        f.stale();
        let other = File::open(f.path()).unwrap();
        other.try_lock().unwrap();
        assert!(inspect(&f.path()).starts_with("Busy:"));
        assert!(Ownership::at(f.path()).is_err());
        assert!(f.path().exists());
    }
    #[test]
    fn malformed_or_foreign_records_are_untouched() {
        let f = Fixture::new("foreign");
        let h = host().unwrap();
        for data in [
            "".to_string(),
            "0\npython\nlocalhost\n".to_string(),
            "2147483646\ncorestat\nother-machine.invalid\n".to_string(),
            format!("2147483646\nother-program\n{h}\n"),
            format!("2147483646\npython\n{h}\nunrecognized-machine-id\n"),
        ] {
            f.set(&data);
            assert!(Ownership::at(f.path()).is_err());
            assert_eq!(fs::read_to_string(f.path()).unwrap(), data);
        }
    }
    #[test]
    fn links_are_never_followed() {
        let f = Fixture::new("links");
        f.stale();
        let other = f.0.join("unrelated");
        fs::rename(f.path(), &other).unwrap();
        symlink(&other, f.path()).unwrap();
        assert!(Ownership::at(f.path()).is_err());
        fs::remove_file(f.path()).unwrap();
        fs::hard_link(&other, f.path()).unwrap();
        assert!(Ownership::at(f.path()).is_err());
        assert_eq!(
            fs::read_to_string(other).unwrap().lines().next(),
            Some("2147483646")
        )
    }
    #[test]
    fn drop_leaves_a_replacement_alone() {
        let f = Fixture::new("replaced");
        assert!(inspect(&f.path()).starts_with("Free:"));
        assert!(!f.path().exists());
        let lock = Ownership::at(f.path()).unwrap();
        fs::rename(f.path(), f.0.join("old")).unwrap();
        f.set("other app");
        assert!(!lock.owned());
        drop(lock);
        assert_eq!(fs::read_to_string(f.path()).unwrap(), "other app")
    }
}
