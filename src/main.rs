#![deny(unsafe_code)]
mod control;
mod dashboard;
mod desktop;
mod guard;
mod host;
mod monitor;
mod ownership;
#[cfg(test)]
mod preview;
mod storage;
mod worker;

use control::{Action, Lights, Mode};
use host::Linux;
use slint::{CloseRequestResponse, ComponentHandle, Timer, TimerMode};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::mpsc::Sender,
    time::Duration,
};
use worker::{Update, Worker};
slint::include_modules!();

const HELP: &str = concat!(
    "CoreStat ",
    env!("CARGO_PKG_VERSION"),
    " · Linux laptop monitor
  corestat [--read-only] [--tray] [--smartctl]
  corestat --enable-controls [--restore-curve] [--smartctl]
  corestat --demo
  corestat --diagnostics
  corestat --check-lock     Inspect the legacy lock without changing it
  corestat --show-legacy    Request the old Python panel window

The default session only reads sensors. --enable-controls explicitly permits
Acer control commands for this session. --restore-curve imports a previously
enabled legacy curve. --smartctl opts in to supplemental SMART queries.
Quit existing fan tools before enabling control. Never launch the GUI as root."
);

fn diagnose() {
    let h = Linux;
    let mut m = monitor::Monitor::default();
    let mut s = monitor::Snapshot::default();
    m.update(&h, &mut s);
    std::thread::sleep(Duration::from_secs(1));
    m.update(&h, &mut s);
    s.drives = storage::drives(&h, false);
    s.battery = storage::batteries(&h);
    println!("CoreStat · read-only diagnostic");
    for (k, v) in monitor::inventory(&h, &s) {
        println!("{k}: {v}")
    }
    println!(
        "CPU: {} / {}",
        monitor::val(s.cpu_load, "%"),
        monitor::val(s.cpu_temp, " °C")
    );
    for g in s.gpus {
        println!("{}: {}", g.id, g.state)
    }
    for d in s.drives.iter().chain(s.battery.iter()) {
        for (k, v) in &d.rows {
            println!("{} · {k}: {v}", d.id)
        }
    }
    for name in [host::FAN, host::LIMIT, host::STATIC, host::EFFECT] {
        let path = host::acer(name);
        println!(
            "{name}: {}",
            if std::path::Path::new(&path).exists() {
                "present"
            } else {
                "unavailable"
            }
        );
    }
    println!(
        "Power profile: {}",
        host::profile(&h).unwrap_or_else(|| "unavailable".into())
    );
}
fn ui_actions(ui: &App, tx: Option<Sender<Action>>) {
    let weak = ui.as_weak();
    let mut last = 0;
    ui.on_command(move |name, value| {
        if name == "quit" {
            let _ = slint::quit_event_loop();
            return;
        }
        let Some(ref tx) = tx else { return };
        let Some(ui) = weak.upgrade() else { return };
        let action = match name.as_str() {
            "fan" => Action::Fan(match value {
                0 => Mode::Auto,
                1 => Mode::Manual(100, 100),
                2 => Mode::Manual(
                    ui.get_left_fan().round() as u8,
                    ui.get_right_fan().round() as u8,
                ),
                _ => Mode::Smart,
            }),
            "light" => {
                if value >= 0 {
                    last = value
                }
                let effect = if last == 0 { 0 } else { ui.get_effect() + 1 };
                Action::Light(Lights {
                    colors: [
                        ui.get_zone_a(),
                        ui.get_zone_b(),
                        ui.get_zone_c(),
                        ui.get_zone_d(),
                    ]
                    .map(|v| v.to_string()),
                    brightness: ui.get_brightness().round() as u8,
                    speed: ui.get_speed().round() as u8,
                    effect: effect as usize,
                    reverse: ui.get_direction() == 1,
                })
            }
            "profile" => Action::Profile(value as usize),
            "limit" => Action::Charge(value == 1),
            _ => return,
        };
        if tx.send(action).is_err() {
            ui.set_alert("Control service stopped".into())
        }
    });
}
fn show(ui: &App) {
    ui.window().set_minimized(false);
    if let Err(e) = ui.show() {
        eprintln!("Could not show CoreStat: {e}")
    }
}
fn make_tray(ui: &App) -> Option<Rc<Tray>> {
    if !desktop::tray_host() {
        return None;
    }
    let tray = Rc::new(Tray::new().ok()?);
    tray.set_automatic(desktop::enabled());
    let window = ui.as_weak();
    let weak = Rc::downgrade(&tray);
    tray.on_action(move |i| {
        let Some(ui) = window.upgrade() else { return };
        match i {
            0 => show(&ui),
            1 => match desktop::toggle() {
                Ok(on) => {
                    if let Some(t) = weak.upgrade() {
                        t.set_automatic(on)
                    }
                }
                Err(e) => {
                    ui.set_alert(e.to_string().into());
                    show(&ui)
                }
            },
            2..=4 => ui.invoke_command("profile".into(), i - 2),
            _ => {
                let _ = slint::quit_event_loop();
            }
        }
    });
    tray.show().ok()?;
    Some(tray)
}
fn desktop_app(
    instance: desktop::Instance,
    demo: bool,
    tray_start: bool,
    settings: Option<(bool, bool, bool)>,
) -> Result<(), Box<dyn std::error::Error>> {
    let ui = App::new()?;
    // Match the installed launcher so Plasma can resolve the icon under Wayland.
    slint::set_xdg_app_id("corestat-rust")?;
    dashboard::bind_colors(&ui);
    ui.set_demo(demo);
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    let user = if demo {
        "Alex".into()
    } else {
        desktop::greeting_name()
    };
    ui.set_user(user.into());

    let tray = if demo { None } else { make_tray(&ui) };
    let has_tray = tray.is_some();
    ui.window().on_close_requested(move || {
        if !has_tray {
            let _ = slint::quit_event_loop();
        }
        CloseRequestResponse::HideWindow
    });
    let initial = if demo {
        dashboard::demo()
    } else {
        monitor::Snapshot::default()
    };
    dashboard::render(&ui, &initial, false);
    if !tray_start || !has_tray {
        ui.show()?
    }
    let worker = settings.map(|(controls, smart, restore)| Worker::start(controls, smart, restore));
    ui_actions(&ui, worker.as_ref().map(|w| w.tx.clone()));
    let cache = RefCell::new(Update {
        snapshot: initial,
        enabled: false,
    });
    let previous = Cell::new((0, 0));
    let weak = ui.as_weak();
    let timer = Timer::default();
    let worker = Rc::new(worker);
    let owner = worker.clone();
    let mut disconnected = false;
    timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
        let Some(ui) = weak.upgrade() else { return };
        if instance.requested() {
            show(&ui);
        }
        let key = (ui.get_page(), ui.get_device_index());
        let mut changed = previous.replace(key) != key;
        if let Some(w) = owner.as_ref() {
            w.heartbeat();
            loop {
                match w.updates.try_recv() {
                    Ok(update) => {
                        *cache.borrow_mut() = update;
                        changed = true
                    }
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        if !disconnected {
                            disconnected = true;
                            let mut cached = cache.borrow_mut();
                            cached.enabled = false;
                            cached.snapshot.message =
                                "Sensor worker stopped. Restart CoreStat.".into();
                            changed = true;
                        }
                        break;
                    }
                }
            }
        }
        if changed {
            let state = cache.borrow();
            dashboard::render(&ui, &state.snapshot, state.enabled);
            if let Some(t) = &tray {
                t.set_writing(ui.get_can_profile())
            }
        }
    });
    let result = slint::run_event_loop_until_quit();
    timer.stop();
    drop(timer);
    if let Some(w) = worker.as_ref() {
        w.stop()
    }
    result?;
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let has = |key: &str| args.iter().any(|arg| arg == key);
    if has("--help") || has("-h") {
        println!("{HELP}");
        return Ok(());
    }
    if has("--version") {
        println!("CoreStat {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if args == ["--diagnostics"] {
        diagnose();
        return Ok(());
    }
    if rustix::process::geteuid().is_root() {
        return Err("Run CoreStat as a normal desktop user".into());
    }
    if args == ["--check-lock"] {
        ownership::report();
        return Ok(());
    }
    if args == ["--show-legacy"] {
        ownership::show_legacy()?;
        return Ok(());
    }
    if args == ["--fan-watchdog"] {
        if let Err(e) = guard::child() {
            println!("{e}");
            eprintln!("{e}");
            std::process::exit(1)
        }
        return Ok(());
    }
    for arg in &args {
        if !matches!(
            arg.as_str(),
            "--read-only"
                | "--tray"
                | "--smartctl"
                | "--enable-controls"
                | "--restore-curve"
                | "--demo"
        ) {
            return Err(format!("Unknown option {arg}. Use --help.").into());
        }
    }
    let demo = has("--demo");
    let controls = has("--enable-controls");
    if (controls && (has("--read-only") || demo)) || (has("--restore-curve") && !controls) {
        return Err("Incompatible control options. See --help.".into());
    }
    let Some(instance) = desktop::Instance::claim()? else {
        return Ok(());
    };
    let restore = has("--restore-curve") && desktop::legacy_curve();
    let worker = (!demo).then_some((controls, has("--smartctl"), restore));
    desktop_app(instance, demo, has("--tray"), worker)
}
