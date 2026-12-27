use crate::{
    control::*,
    guard::Guard,
    host::*,
    monitor::{self, Monitor, Snapshot},
    storage,
};
use std::{
    cell::RefCell,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};
pub struct Update {
    pub snapshot: Snapshot,
    pub enabled: bool,
}
pub struct Worker {
    pub tx: Sender<Action>,
    pub updates: Receiver<Update>,
    handle: RefCell<Option<thread::JoinHandle<()>>>,
    ui_heartbeat: Arc<AtomicU64>,
}
impl Worker {
    pub fn start(controls: bool, smart: bool, restore: bool) -> Self {
        let (tx, rx) = mpsc::channel();
        let (results, updates) = mpsc::channel();
        let ui_heartbeat = Arc::new(AtomicU64::new(boot_time().as_secs()));
        let pulse = ui_heartbeat.clone();
        let handle = thread::spawn(move || run(controls, smart, restore, rx, results, pulse));
        Self {
            tx,
            updates,
            handle: RefCell::new(Some(handle)),
            ui_heartbeat,
        }
    }
    pub fn heartbeat(&self) {
        self.ui_heartbeat
            .store(boot_time().as_secs(), Ordering::Relaxed)
    }
    pub fn stop(&self) {
        let _ = self.tx.send(Action::Quit);
        if let Some(handle) = self.handle.borrow_mut().take() {
            let _ = handle.join();
        }
    }
}
fn writable(file: &str) -> bool {
    rustix::fs::access(acer(file), rustix::fs::Access::WRITE_OK).is_ok()
}
fn run(
    controls: bool,
    smart: bool,
    restore: bool,
    rx: Receiver<Action>,
    results: Sender<Update>,
    pulse: Arc<AtomicU64>,
) {
    let mut notice = String::new();
    let io = if controls {
        match Guard::start() {
            Ok(guard) => Some(Live(guard)),
            Err(e) => {
                notice = e;
                None
            }
        }
    } else {
        None
    };
    let mut c = Controller::new(io);
    let (fast_tx, fast_rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut m = Monitor::default();
        let mut s = Snapshot::default();
        loop {
            let start = Instant::now();
            m.update(&Linux, &mut s);
            s.can_fan = writable(FAN) && !s.fan_mode.is_empty();
            s.can_limit = writable(LIMIT) && s.charge_limit.is_some();
            s.can_light = writable(STATIC);
            if fast_tx.send(s.clone()).is_err() {
                return;
            }
            thread::sleep(Duration::from_secs(1).saturating_sub(start.elapsed()));
        }
    });
    let (slow_tx, slow_rx) = mpsc::sync_channel(1);
    let refresh = Arc::new(AtomicBool::new(false));
    let flag = refresh.clone();
    thread::spawn(move || {
        let mut drives = Vec::new();
        let mut last = None;
        loop {
            if last.is_none_or(|t: Instant| t.elapsed() >= Duration::from_secs(60)) {
                drives = storage::drives(&Linux, smart);
                last = Some(Instant::now())
            }
            let data = (
                drives.clone(),
                storage::batteries(&Linux),
                profile(&Linux).unwrap_or_default(),
            );
            if slow_tx.send(data).is_err() {
                return;
            }
            for _ in 0..50 {
                thread::sleep(Duration::from_millis(100));
                if flag.swap(false, Ordering::Relaxed) {
                    break;
                }
            }
        }
    });
    let mut data = Snapshot::default();
    let mut renew = restore;
    let mut heartbeat = Duration::ZERO;
    let mut stale = false;
    loop {
        let mut dirty = false;
        if let Ok(mut update) = fast_rx.try_recv() {
            update.drives = std::mem::take(&mut data.drives);
            update.battery = std::mem::take(&mut data.battery);
            update.profile = std::mem::take(&mut data.profile);
            data = update;
            if stale && notice.starts_with("Stale readings") {
                notice.clear()
            }
            stale = false;
            dirty = true;
            if renew {
                renew = false;
                if let Err(e) = c.dispatch(Action::Fan(Mode::Smart), &data, boot_time) {
                    notice = format!("Curve not restored: {e}")
                }
            }
        }
        if let Ok((drives, battery, profile)) = slow_rx.try_recv() {
            data.drives = drives;
            data.battery = battery;
            data.profile = profile;
            dirty = true;
        }
        let now = boot_time();
        if c.io.is_some() && now.as_secs().saturating_sub(pulse.load(Ordering::Relaxed)) >= 6 {
            notice = match c.shutdown() {
                Ok(()) => {
                    "Controls paused after UI inactivity. Restart CoreStat to re-enable.".into()
                }
                Err(e) => format!("Could not confirm automatic fan control: {e}"),
            };
            c.io = None;
            dirty = true;
        }
        if !stale
            && data.read_at != Duration::ZERO
            && now.saturating_sub(data.read_at) >= Duration::from_secs(5)
        {
            stale = true;
            dirty = true;
            data.cpu_temp = None;
            data.cpu_load = None;
            data.fans = [None, None];
            for g in &mut data.gpus {
                g.temp = None;
                g.load = None;
                g.state = "Stale".into()
            }
            notice = "Stale readings. Waiting for fresh samples.".into()
        }
        if now.saturating_sub(heartbeat) >= Duration::from_secs(1) {
            heartbeat = now;
            if let Err(e) = c.tick(&data, now) {
                notice = e;
                dirty = true
            }
        }
        match rx.try_recv() {
            Ok(Action::Quit) | Err(TryRecvError::Disconnected) => break,
            Ok(action) => {
                notice = match c.dispatch(action, &data, boot_time) {
                    Ok(()) => "Settings sent. Device readings refresh automatically.".into(),
                    Err(e) => e,
                };
                refresh.store(true, Ordering::Relaxed);
                dirty = true;
            }
            Err(TryRecvError::Empty) => {}
        }
        if let Err(e) = c.frame() {
            notice = e;
            dirty = true
        }
        if dirty {
            data.hardware = monitor::inventory(&Linux, &data);
            data.message = notice.clone();
            let mut snapshot = data.clone();
            if c.mode == Mode::Smart {
                snapshot.fan_mode = format!("Smart Curve   ·   {}", data.fan_mode)
            }
            if results
                .send(Update {
                    snapshot,
                    enabled: c.io.is_some(),
                })
                .is_err()
            {
                break;
            }
        }
        thread::sleep(Duration::from_millis(50));
    }
    if let Err(e) = c.shutdown() {
        eprintln!("Controller shutdown: {e}")
    }
}
