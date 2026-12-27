use crate::{App, Meter, Reading, monitor::*, storage::Device};
use slint::{ComponentHandle, ModelRc, VecModel};
use std::{collections::VecDeque, rc::Rc};

fn model<T: 'static + Clone>(data: Vec<T>) -> ModelRc<T> {
    Rc::new(VecModel::from(data)).into()
}
fn meter(
    name: &str,
    num: Value,
    unit: &str,
    caption: &str,
    info: String,
    sub: String,
    level: Value,
) -> Meter {
    Meter {
        name: name.into(),
        number: val(num, unit).into(),
        caption: caption.into(),
        info: info.into(),
        sub: sub.into(),
        level: level.unwrap_or(-1.) as f32,
    }
}
fn capacity(name: &str, amount: Option<(f64, f64)>) -> Meter {
    let Some((used, total)) = amount else {
        return meter(
            name,
            None,
            "%",
            "Unavailable",
            String::new(),
            String::new(),
            None,
        );
    };
    let v = percent(used, total);
    meter(
        name,
        v,
        "%",
        "Used",
        format!("{used:.1} / {total:.1} GiB"),
        format!("{:.1} GiB free", total - used),
        v,
    )
}
fn meters(s: &Snapshot) -> Vec<Meter> {
    let cpu = meter(
        &s.cpu,
        s.cpu_temp,
        "°C",
        "Temperature",
        format!("Load   {}", val(s.cpu_load, "%")),
        format!("CPU fan   {}", val(s.fans[0], " RPM")),
        s.cpu_temp,
    );
    let gpu = if let Some(g) = s.gpus.first() {
        let (n, unit, label) = if g.temp.is_some() {
            (g.temp, "°C", "Temperature")
        } else if g.load.is_some() {
            (g.load, "%", "Load")
        } else {
            (
                None,
                "",
                if g.state == "Asleep" {
                    "Asleep"
                } else {
                    "Unavailable"
                },
            )
        };
        let vram = if let (Some(u), Some(t)) = (g.used, g.total) {
            format!("{u:.0} / {t:.0} MiB")
        } else {
            g.state.clone()
        };
        meter(
            &g.name,
            n,
            unit,
            label,
            format!("Load   {}", val(g.load, "%")),
            vram,
            n,
        )
    } else {
        meter(
            "No device",
            None,
            "",
            "Unavailable",
            String::new(),
            String::new(),
            None,
        )
    };
    let mut m = vec![
        cpu,
        gpu,
        capacity("System memory", s.ram),
        capacity("Home filesystem", s.space),
    ];
    for n in s.fans {
        m.push(meter(
            "Cooling",
            n,
            "",
            "RPM",
            "Live tachometer".into(),
            "Scale   0–7000 RPM".into(),
            n.map(|x| x / 70.),
        ));
    }
    m
}
fn table(rows: &Rows) -> Vec<Reading> {
    rows.iter()
        .map(|(k, v)| Reading {
            label: k.as_str().into(),
            detail: v.as_str().into(),
            percent: -1.,
        })
        .collect()
}
fn samples(ui: &App, name: &str, data: &VecDeque<f32>) {
    ui.set_graph_title(name.into());
    // Do not make unavailable sensors look like sustained zero utilization.
    ui.set_samples(model(if data.iter().any(|v| *v >= 0.) {
        data.iter().copied().collect()
    } else {
        Vec::new()
    }))
}
fn battery_model(d: &Device) -> &str {
    match d.name.trim() {
        "" => "Unavailable",
        name if name == d.id => "Unavailable",
        name => name,
    }
}

fn device(ui: &App, devices: &[Device], index: usize) -> Vec<Reading> {
    ui.set_device_count(devices.len() as i32);
    if let Some(d) = devices.get(index) {
        if ui.get_page() == 3 {
            ui.set_battery_model(battery_model(d).into());
            ui.set_battery_id(d.id.as_str().into());
            ui.set_battery_level(
                d.level.filter(|n| (0.0..=100.0).contains(n)).unwrap_or(-1.) as f32
            );
        } else {
            ui.set_selected_name(format!("{}   ·   {}", d.name, d.id).into());
        }
        return table(&d.rows);
    }
    ui.set_battery_model("".into());
    ui.set_battery_id("".into());
    ui.set_battery_level(-1.);
    ui.set_selected_name("No device detected".into());
    Vec::new()
}
fn stat(label: &str, value: impl Into<slint::SharedString>, percent: Value) -> Reading {
    Reading {
        label: label.into(),
        detail: value.into(),
        percent: percent.unwrap_or(-1.) as f32,
    }
}

fn cpu_stats(s: &Snapshot) -> Vec<Reading> {
    let hottest = s.cores.iter().filter_map(|c| c.temp).reduce(f64::max);
    let clocks = s.cores.iter().filter_map(|c| c.mhz);
    let count = clocks.clone().count();
    let frequency = (count > 0).then(|| clocks.sum::<f64>() / count as f64);
    vec![
        stat("Total load", val(s.cpu_load, "%"), s.cpu_load),
        stat("Package", val(s.cpu_temp, " °C"), None),
        stat("Hottest core", val(hottest, " °C"), None),
        stat("Mean clock", val(frequency, " MHz"), None),
    ]
}

fn core_row(c: &Core) -> crate::ThreadRow {
    crate::ThreadRow {
        name: c.name.as_str().into(),
        percent: c.load.unwrap_or(-1.) as f32,
        load: val(c.load, "%").into(),
        frequency: val(c.mhz, " MHz").into(),
        temperature: val(c.temp, " °C").into(),
        low: val(c.low, " °C").into(),
        high: val(c.high, " °C").into(),
    }
}

// Group inventory by category, preserving the order and identity of multiple devices.
fn inventory_groups(s: &Snapshot) -> Vec<crate::Group> {
    let mut buckets: [Rows; 5] = Default::default();
    for (key, value) in &s.hardware {
        let index = match key.as_str() {
            "Processor" | "CPU topology" | "Usable memory" | "Memory" => 1,
            k if k.starts_with("GPU · ") => 2,
            k if s.drives.iter().any(|d| d.id == k) => 3,
            k if s.battery.iter().any(|d| d.id == k) => 4,
            _ => 0,
        };
        if index == 4 {
            let model = if value == key {
                "Unavailable"
            } else {
                value.as_str()
            };
            buckets[index].push((
                format!("Linux ID   ·   {key}"),
                format!("Model   ·   {model}"),
            ));
        } else {
            buckets[index].push((key.clone(), value.clone()));
        }
    }
    [
        "System & firmware",
        "Processor & memory",
        "Graphics",
        "Storage",
        "Battery",
    ]
    .into_iter()
    .zip(buckets)
    .filter(|(_, rows)| !rows.is_empty())
    .map(|(title, rows)| crate::Group {
        title: title.into(),
        items: model(table(&rows)),
    })
    .collect()
}

fn as_percent(value: &str) -> Value {
    value
        .strip_suffix('%')?
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.)
}

fn gpu_stats(g: &Gpu) -> Vec<Reading> {
    // Visible client counters are narrower than total device load. Never present one as the other.
    if g.load.is_none() {
        let engines: Vec<_> = g
            .more
            .iter()
            .filter_map(|(key, value)| {
                let engine = key.strip_suffix(" · visible clients")?;
                Some(stat(engine, value.as_str(), as_percent(value)))
            })
            .take(4)
            .collect();
        if !engines.is_empty() {
            return engines;
        }
        if g.temp.is_none() && g.used.is_none() {
            return Vec::new();
        }
    }
    let memory = g.used.zip(g.total).and_then(|(u, t)| percent(u, t));
    let power = g
        .more
        .iter()
        .find(|(k, _)| k == "Power draw")
        .map(|(_, v)| v.as_str());
    let mut stats = vec![
        stat("GPU load", val(g.load, "%"), g.load),
        stat("Temperature", val(g.temp, " °C"), None),
        stat("VRAM used", val(memory, "%"), memory),
    ];
    if let Some(value) = power {
        stats.push(stat("Power draw", value, None));
    }
    stats
}

fn gpu_details(g: &Gpu) -> Vec<Reading> {
    let mut details = vec![
        stat("State", g.state.as_str(), None),
        stat("PCI address", g.id.as_str(), None),
        stat("Driver", g.driver.as_str(), None),
    ];
    if g.used.is_some() || g.total.is_some() {
        details.push(stat(
            "VRAM used / total",
            format!("{} / {}", val(g.used, " MiB"), val(g.total, " MiB")),
            None,
        ));
    }
    if g.load.is_none()
        && g.temp.is_some()
        && g.more
            .iter()
            .any(|(key, _)| key.ends_with(" · visible clients"))
    {
        details.push(stat("Temperature", val(g.temp, " °C"), None));
    }
    for (key, value) in &g.more {
        if key != "Power draw" {
            details.push(stat(key, value.as_str(), as_percent(value)));
        }
    }
    details
}

pub fn render(ui: &App, s: &Snapshot, writing: bool) {
    ui.set_meters(model(meters(s)));
    ui.set_writing(writing);
    ui.set_can_fan(writing && s.can_fan);
    ui.set_can_light(writing && s.can_light);
    ui.set_can_limit(writing && s.can_limit);
    ui.set_can_profile(writing && s.can_fan && s.can_light && !s.profile.is_empty());
    ui.set_limited(s.charge_limit == Some(true));
    let mode: String = match s.fan_mode.as_str() {
        "0,0" => "Auto".into(),
        "" => "Unavailable".into(),
        x => x.into(),
    };
    ui.set_fan_state(format!("Fan mode   /   {mode}").into());
    let page = ui.get_page();
    let count = match page {
        3 => s.battery.len(),
        6 => s.gpus.len(),
        7 => s.drives.len(),
        _ => 0,
    };
    if ui.get_device_index() as usize >= count {
        ui.set_device_index(0)
    }
    let idx = ui.get_device_index() as usize;
    ui.set_state(
        format!(
            "Power mode   /   {}",
            if s.profile.is_empty() {
                "Unavailable"
            } else {
                &s.profile
            }
        )
        .into(),
    );
    let mut note = s.message.clone();
    if note.is_empty() && writing {
        note = match page {
            1 if !s.can_fan => "Fan controls unavailable. Check Linuwu-Sense and write permission.",
            2 if !s.can_light => {
                "Keyboard controls unavailable. Check four-zone lighting support and permissions."
            }
            3 if !s.can_limit => "Charge limit unavailable. Check Acer support and permissions.",
            _ => "",
        }
        .into()
    }
    ui.set_alert(note.into());
    let mut data = Vec::new();
    let info = match page {
        3 => {
            data = device(ui, &s.battery, idx);
            match s.charge_limit {
                _ if s.battery.is_empty() => "No battery information available",
                Some(true) => "80% charging limit is on",
                Some(false) => "80% charging limit is off",
                None => "Charging limit unavailable",
            }
        }
        4 => {
            ui.set_groups(model(inventory_groups(s)));
            ui.set_group_rows(s.hardware.len() as i32);
            "System inventory   /   Private device identifiers omitted"
        }
        5 => {
            ui.set_stats(model(cpu_stats(s)));
            ui.set_threads(model(s.cores.iter().map(core_row).collect()));
            samples(ui, "Total CPU load   /   %", &s.cpu_series);
            "Logical CPUs   ·   Min and max temperatures cover this session."
        }
        6 => {
            ui.set_device_count(s.gpus.len() as i32);
            if let Some(g) = s.gpus.get(idx) {
                ui.set_selected_name(g.name.clone().into());
                ui.set_stats(model(gpu_stats(g)));
                data = gpu_details(g);
                let scoped = g.load.is_none()
                    && (matches!(g.driver.as_str(), "i915" | "xe")
                        || g.more
                            .iter()
                            .any(|(key, _)| key.ends_with(" · visible clients")));
                samples(
                    ui,
                    if scoped {
                        "Render activity   /   visible clients only · %"
                    } else {
                        "GPU load   /   %"
                    },
                    &g.series,
                );
                if scoped {
                    "Visible clients only   ·   Total GPU load is unavailable. Bars are capped at 100%."
                } else {
                    "Device details   ·   A dash indicates an unavailable reading."
                }
            } else {
                ui.set_selected_name("No GPU detected".into());
                ui.set_stats(model(Vec::new()));
                samples(ui, "GPU load", &VecDeque::new());
                "Waiting for a graphics device."
            }
        }
        7 => {
            data = device(ui, &s.drives, idx);
            "Endurance consumed is a vendor estimate. Home filesystem usage is shown separately."
        }
        _ => "",
    };
    ui.set_rows(model(data));
    ui.set_page_info(info.into())
}
pub fn demo() -> Snapshot {
    let graph = |scale: f32| {
        (0..60)
            .map(|i| scale + ((i * 31 % 15) as f32) * 0.8 + (i as f32 * 0.5).sin() * 9.)
            .collect()
    };
    let rows = |data: &[(&str, &str)]| {
        data.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect::<Rows>()
    };
    Snapshot {
        cpu: "Core i7-10750H".into(),
        cpu_load: Some(32.),
        cpu_temp: Some(62.),
        cpu_series: graph(27.),
        cores: (0..12)
            .map(|i| Core {
                physical: Some((0, (i % 6) as u32)),
                name: format!("CPU {i}   ·   P0  C{}", i % 6),
                load: Some(7. + (i * 13 % 52) as f64),
                mhz: Some(2480.),
                temp: Some(55. + (i % 6) as f64),
                low: Some(39.),
                high: Some(71.),
            })
            .collect(),
        gpus: vec![
            Gpu {
                id: "0000:01:00.0".into(),
                name: "GeForce GTX 1660 Ti".into(),
                driver: "nvidia".into(),
                state: "Active".into(),
                load: Some(43.),
                temp: Some(56.),
                used: Some(2080.),
                total: Some(6144.),
                series: graph(39.),
                more: rows(&[
                    ("Core clock", "1410 MHz"),
                    ("Power draw", "41 W"),
                    ("Memory clock", "6001 MHz"),
                    ("Encoder", "0%"),
                    ("Decoder", "15%"),
                    ("Performance state", "P2"),
                ]),
                ..Default::default()
            },
            Gpu {
                id: "0000:00:02.0".into(),
                name: "Intel UHD Graphics".into(),
                driver: "i915".into(),
                state: "Visible engines only".into(),
                series: graph(11.),
                more: rows(&[
                    ("copy · visible clients", "1.2%"),
                    ("render · visible clients", "12%"),
                    ("video · visible clients", "0%"),
                    ("video-enhance · visible clients", "0%"),
                ]),
                ..Default::default()
            },
        ],
        fans: [Some(2841.), Some(2660.)],
        fan_mode: "0,0".into(),
        profile: "balanced".into(),
        charge_limit: Some(true),
        ram: Some((9.3, 15.6)),
        space: Some((324.2, 476.9)),
        hardware: rows(&[
            ("Manufacturer", "Acer"),
            ("Laptop", "Nitro AN515-55"),
            ("Operating system", "Fedora Linux"),
            ("Processor", "Intel Core i7-10750H"),
            ("CPU topology", "6 cores · 12 threads"),
            ("GPU · nvidia", "GeForce GTX 1660 Ti"),
            ("GPU · i915", "Intel UHD Graphics"),
            ("Memory", "15.6 GiB"),
            ("nvme0n1", "NVMe SSD"),
            ("BAT0", "Internal battery"),
        ]),
        battery: vec![Device {
            id: "BAT0".into(),
            name: "Internal battery".into(),
            level: Some(72.),
            rows: rows(&[
                ("Status", "Discharging"),
                ("Charge", "72%"),
                ("Full capacity", "48 Wh"),
                ("Design capacity", "60 Wh"),
                ("Battery health", "80.0%"),
                ("Cycles", "210"),
                ("Voltage", "15.2 V"),
            ]),
        }],
        drives: vec![Device {
            id: "nvme0n1".into(),
            name: "NVMe SSD".into(),
            level: None,
            rows: rows(&[
                ("Physical capacity", "476.9 GiB"),
                ("Temperature", "43 °C"),
                ("Critical warnings", "None"),
                ("Endurance consumed", "7%"),
                ("Media errors", "0"),
                ("Source", "Simulated"),
            ]),
        }],
        ..Default::default()
    }
}
fn paint(text: &str) -> slint::Color {
    let [r, g, b] = crate::control::rgb(text).unwrap_or([73, 73, 75]);
    slint::Color::from_rgb_u8(r, g, b)
}
fn hex(c: slint::Color) -> slint::SharedString {
    format!("{:02x}{:02x}{:02x}", c.red(), c.green(), c.blue()).into()
}
pub fn bind_colors(ui: &App) {
    let ink = ui.global::<crate::Ink>();
    ink.on_paint(|value| paint(value.as_str()));
    ink.on_valid(|value| crate::control::rgb(value.as_str()).is_ok());
    ink.on_hex(hex);
}

#[cfg(test)]
mod tests {
    use super::*;
    use slint::Model;

    #[test]
    fn color_values_round_trip() {
        for (entry, expected) in [
            (" #Ab34F2 ", "ab34f2"),
            ("ffffff", "ffffff"),
            ("000000", "000000"),
            ("00C2FF", "00c2ff"),
        ] {
            assert_eq!(hex(paint(entry)), expected);
        }
        for bad in ["##ffffff", "fffff", "xyzzyz", "", "😄ff", "ff000000"] {
            assert!(crate::control::rgb(bad).is_err());
        }
    }
    #[test]
    fn inventory_omits_empty_groups_and_preserves_adapters() {
        let mut s = demo();
        let groups = inventory_groups(&s);
        assert_eq!(groups.len(), 5);
        assert_eq!(groups[2].items.row_count(), 2);
        assert_eq!(
            groups.iter().map(|g| g.items.row_count()).sum::<usize>(),
            s.hardware.len()
        );
        s.hardware.retain(|(k, _)| k != "BAT0");
        assert_eq!(inventory_groups(&s).len(), 4);
        assert!(inventory_groups(&Snapshot::default()).is_empty());
    }
    #[test]
    fn mean_frequency_and_max_skip_absent_sensors() {
        let mut s = demo();
        s.cores[0].mhz = None;
        s.cores[1].temp = Some(75.);
        let stats = cpu_stats(&s);
        assert_eq!(stats[2].detail, "75 °C");
        assert_eq!(stats[3].detail, "2480 MHz");
        assert!(
            cpu_stats(&Snapshot::default())
                .iter()
                .all(|x| x.detail == "—")
        );
    }
    #[test]
    fn engine_visibility_is_not_total_gpu_use() {
        let s = demo();
        let discrete = gpu_stats(&s.gpus[0]);
        assert_eq!(discrete[0].label, "GPU load");
        assert_eq!(discrete[2].detail, "34%");
        let scoped = gpu_stats(&s.gpus[1]);
        assert_eq!(scoped.len(), 4);
        assert!(scoped.iter().all(|x| x.label != "GPU load"));
        assert_eq!(scoped[1].percent, 12.);
        assert!(gpu_stats(&Gpu::default()).is_empty());
        assert_eq!(as_percent("120.5%"), Some(120.5));
        assert_eq!(as_percent("—"), None);
    }
}
