//! Render the actual compact interface and drive its controls without hardware.
use crate::{App, dashboard};
use slint::{
    ComponentHandle, PhysicalSize, Rgb8Pixel,
    platform::{
        self, Platform, WindowAdapter, WindowEvent,
        software_renderer::{MinimalSoftwareWindow, RepaintBufferType},
    },
};
use std::{cell::RefCell, io::Write, rc::Rc};

struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    links: Rc<RefCell<Vec<String>>>,
}
impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn open_url(&self, url: &str) -> Result<(), slint::PlatformError> {
        self.links.borrow_mut().push(url.to_owned());
        Ok(())
    }
}
fn render(window: &MinimalSoftwareWindow, name: &str) -> Vec<Rgb8Pixel> {
    let size = window.size();
    let (w, h) = (size.width, size.height);
    window.request_redraw();
    platform::update_timers_and_animations();
    let mut pixels = vec![Rgb8Pixel::default(); (w * h) as usize];
    assert!(window.draw_if_needed(|renderer| {
        renderer.render(&mut pixels, w as usize);
    }));
    assert!(pixels.iter().filter(|p| p.r > 125).count() > 500);
    if let Ok(dir) = std::env::var("CORESTAT_PREVIEW_DIR") {
        let mut out = std::io::BufWriter::new(
            std::fs::File::create(format!("{dir}/{w}-{name}.ppm")).unwrap(),
        );
        writeln!(out, "P6\n{w} {h}\n255").unwrap();
        for p in &pixels {
            out.write_all(&[p.r, p.g, p.b]).unwrap()
        }
    }
    pixels
}

#[test]
fn all_views_render() {
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let links = Rc::new(RefCell::new(Vec::new()));
    platform::set_platform(Box::new(Headless {
        window: window.clone(),
        links: links.clone(),
    }))
    .unwrap();
    let ui = App::new().unwrap();
    slint::set_xdg_app_id("corestat-rust").unwrap();
    ui.set_demo(true);
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    ui.set_user("Alex".into());
    dashboard::bind_colors(&ui);
    let demo = dashboard::demo();
    dashboard::render(&ui, &demo, false);
    ui.show().unwrap();
    for scale_factor in [1.0, 1.25, 1.5] {
        window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor });
        let w = (800. * scale_factor) as u32;
        let h = (768. * scale_factor) as u32;
        window.set_size(PhysicalSize::new(w, h));
        for page in 0..10 {
            ui.set_page(if page == 9 { 6 } else { page });
            ui.set_device_index(if page == 9 { 1 } else { 0 });
            dashboard::render(&ui, &demo, false);
            let pixels = render(&window, &page.to_string());
            if page == 3 {
                // The track and the limit button must start and end on the same rows.
                for x in [145, 550] {
                    let column = w * x / 800;
                    let rows = (w * 178 / 800..w * 252 / 800)
                        .filter(|y| pixels[(y * w + column) as usize].r > 22)
                        .collect::<Vec<_>>();
                    assert_eq!(rows, (w * 188 / 800..w * 244 / 800).collect::<Vec<_>>());
                }
            }
            if w != 800 {
                continue;
            }
            match page {
                0 => {
                    for x in [330, 686] {
                        for (top, bottom) in [(175, 300), (410, 555)] {
                            let orange = (top..bottom)
                                .flat_map(|y| (x - 92..x + 40).map(move |dx| (y * w + dx) as usize))
                                .filter(|&i| {
                                    pixels[i].r > 190 && pixels[i].g < 170 && pixels[i].b < 110
                                })
                                .count();
                            assert!(orange > 60, "Gauge missing at {x}, {top}");
                        }
                    }
                    check_home_actions(&ui);
                }
                2 => check_picker(&ui),
                3 => {
                    assert_eq!(ui.get_battery_id(), demo.battery[0].id.as_str());
                    assert_eq!(ui.get_battery_model(), demo.battery[0].name.as_str());
                    let mut other = demo.clone();
                    other.battery[0].name = "AP18E7M".into();
                    other.battery[0].id = "BAT1".into();
                    dashboard::render(&ui, &other, false);
                    render(&window, "sample");
                    other.battery.insert(0, demo.battery[0].clone());
                    ui.set_device_index(1);
                    dashboard::render(&ui, &other, false);
                    assert_eq!(ui.get_battery_model(), "AP18E7M");
                    assert_eq!(ui.get_battery_id(), "BAT1");
                    render(&window, "multi");
                    other.battery[1].name = "BAT1".into();
                    dashboard::render(&ui, &other, false);
                    assert_eq!(ui.get_battery_model(), "Unavailable");
                    other.battery.clear();
                    dashboard::render(&ui, &other, false);
                    assert!(ui.get_battery_id().is_empty());
                    render(&window, "empty");
                }
                4 => {
                    ui.window().dispatch_event(WindowEvent::PointerScrolled {
                        position: slint::LogicalPosition::new(403., 465.),
                        delta_x: 0.,
                        delta_y: -155.,
                    });
                    let scrolled = render(&window, "scrolled");
                    assert!(ui.get_scroll_y() < 0.);
                    let header_end = (211 * w) as usize;
                    assert!(
                        pixels[..header_end] == scrolled[..header_end],
                        "Header moved"
                    );
                    click_at(&ui, 200., 132.);
                    assert_eq!(ui.get_page(), 5);
                    assert_eq!(ui.get_scroll_y(), 0.);
                }
                8 => {
                    assert!(links.borrow().is_empty());
                    // The space on either side of the centered profile is inert.
                    click_at(&ui, 220., 376.);
                    click_at(&ui, 611., 376.);
                    assert!(links.borrow().is_empty());
                    click_at(&ui, 435., 376.);
                    assert_eq!(&*links.borrow(), &["https://github.com/Zayngoodman"]);
                }
                _ => {}
            }
        }
    }
    ui.window().set_maximized(true);
    platform::update_timers_and_animations();
    render(&window, "restore");
    assert!(!ui.window().is_maximized());
}

fn click_at(ui: &App, x: f32, y: f32) {
    use slint::platform::{PointerEventButton, WindowEvent};

    let position = slint::LogicalPosition::new(x, y);
    let button = PointerEventButton::Left;
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed { position, button },
        WindowEvent::PointerReleased { position, button },
    ] {
        ui.window().dispatch_event(event);
    }
    platform::update_timers_and_animations();
}

// Exercise both icon targets with a fake receiver, never the hardware worker.
fn check_home_actions(ui: &App) {
    let commands = Rc::new(std::cell::RefCell::new(Vec::new()));
    let received = commands.clone();
    ui.on_command(move |name, value| {
        received.borrow_mut().push((name.to_string(), value));
    });
    let (gaming, quit, y) = (112., 35., 768.);
    click_at(ui, gaming, y - 96.);
    assert!(commands.borrow().is_empty(), "Read-only profile fired");
    ui.set_can_profile(true);
    click_at(ui, gaming, y - 96.);
    click_at(ui, quit, y - 43.);
    assert_eq!(
        *commands.borrow(),
        vec![("profile".to_owned(), 0), ("quit".to_owned(), 0)]
    );
    ui.set_can_profile(false);
    ui.window()
        .dispatch_event(slint::platform::WindowEvent::PointerMoved {
            position: slint::LogicalPosition::new(480., 32.),
        });
}

// Drive the real controls at the split-screen size, with a fake command receiver.
// Every click before Apply must remain local, including in read-only sessions.
fn check_picker(ui: &App) {
    let click = |x: f32, y: f32| click_at(ui, x, y);
    let commands = Rc::new(std::cell::Cell::new(0));
    let calls = commands.clone();
    ui.on_command(move |name, value| {
        assert_eq!(name, "light");
        assert_eq!(value, 0);
        calls.set(calls.get() + 1);
    });
    click(309., 150.);
    assert_eq!(ui.get_zone(), 1);
    click(449., 403.);
    assert_eq!(ui.get_zone_a(), "ff0000");
    assert_eq!(ui.get_zone_b(), "00c2ff");
    assert_eq!(ui.get_zone_c(), "0000ff");
    assert_eq!(ui.get_zone_d(), "ffffff");
    click(600., 450.);
    assert_eq!(commands.get(), 0);
    click(716., 330.);
    assert_eq!(ui.get_zone(), 4);
    click(509., 375.);
    assert_eq!(ui.get_zone_a(), "ff5a1f");
    assert_eq!(ui.get_zone_b(), ui.get_zone_a());
    assert_eq!(ui.get_zone_c(), ui.get_zone_a());
    assert_eq!(ui.get_zone_d(), ui.get_zone_a());
    click(501., 150.);
    click(449., 375.); // Start from fully saturated red.
    click(203., 466.);
    let [r, g, b] = crate::control::rgb(ui.get_zone_c().as_str()).unwrap();
    assert!(g > 250 && r < 8 && b < 8, "{r},{g},{b}");
    click(254., 376.);
    let [r, g, b] = crate::control::rgb(ui.get_zone_c().as_str()).unwrap();
    assert!(
        (60..=70).contains(&r) && (123..=133).contains(&g) && (60..=70).contains(&b),
        "{r},{g},{b}"
    );
    assert_eq!(ui.get_zone_b(), "ff5a1f");
    ui.set_can_light(true);
    ui.set_zone_d("invalid".into());
    click(600., 450.);
    assert_eq!(commands.get(), 0);
    ui.set_zone_d("#FFFFFF".into());
    click(600., 450.);
    assert_eq!(commands.get(), 1);
    ui.set_can_light(false);
    ui.set_zone_a("ff0000".into());
    ui.set_zone_b("00ff00".into());
    ui.set_zone_c("0000ff".into());
    ui.set_zone_d("ffffff".into());
    ui.set_zone(0);
}
