use crate::{
    host::*,
    monitor::{Rows, Value, val},
};
use serde_json::Value as Json;
#[derive(Clone, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub level: Value,
    pub rows: Rows,
}
impl Device {
    fn add(&mut self, label: &str, v: impl Into<String>) {
        self.rows.push((label.into(), v.into()))
    }
}
pub fn batteries(h: &impl Host) -> Vec<Device> {
    let root = "/sys/class/power_supply";
    let mut result = Vec::new();
    for id in h.list(root) {
        let dir = format!("{root}/{id}");
        let read = |k: &str| h.read(&format!("{dir}/{k}"));
        let number = |k: &str| h.num(&format!("{dir}/{k}"));
        if read("type").as_deref() != Some("Battery")
            || read("present").as_deref() == Some("0")
            || read("scope").as_deref() == Some("Device")
        {
            continue;
        }
        let mut d = Device {
            name: read("model_name").unwrap_or_else(|| id.clone()),
            level: number("capacity"),
            id,
            ..Default::default()
        };
        d.add("Status", read("status").unwrap_or_else(|| "Unknown".into()));
        d.add("Charge", val(d.level, "%"));
        let mut health = None;
        for (kind, unit, scale) in [("energy", "Wh", 1e6), ("charge", "mAh", 1e3)] {
            let (Some(full), Some(design)) = (
                number(&format!("{kind}_full")),
                number(&format!("{kind}_full_design")),
            ) else {
                continue;
            };
            if design <= 0. || full <= 0. {
                continue;
            }
            health = Some(full / design * 100.);
            d.add("Full capacity", format!("{:.2} {unit}", full / scale));
            d.add("Design capacity", format!("{:.2} {unit}", design / scale));
            break;
        }
        d.add(
            "Battery health",
            health
                .map(|v| format!("{v:.1}%"))
                .unwrap_or_else(|| "Unavailable · no matching capacities".into()),
        );
        d.add("Cycles", val(number("cycle_count"), ""));
        d.add(
            "Voltage",
            number("voltage_now")
                .map(|v| format!("{:.2} V", v / 1e6))
                .unwrap_or_else(|| "—".into()),
        );
        result.push(d)
    }
    result
}
const SERVICE: &str = "org.freedesktop.UDisks2";
const NVME: &str = "org.freedesktop.UDisks2.NVMe.Controller";
const ATA: &str = "org.freedesktop.UDisks2.Drive.Ata";
fn dbus(h: &impl Host, path: &str, interface: &str, method: &str, extra: &[&str]) -> Option<Json> {
    let mut args = vec![
        "--system",
        "--json=short",
        "call",
        SERVICE,
        path,
        interface,
        method,
    ];
    args.extend(extra);
    let j: Json = serde_json::from_str(&h.run("busctl", &args).ok()?).ok()?;
    Some(j.get("data")?.get(0)?.clone())
}
fn raw<'a>(j: &'a Json, key: &str) -> &'a Json {
    let a = &j[key];
    a.get("data").unwrap_or(a)
}
fn udisks(h: &impl Host, all: &Json, d: &mut Device) -> bool {
    let block = format!("/org/freedesktop/UDisks2/block_devices/{}", d.id);
    let Some(path) = raw(&all[block]["org.freedesktop.UDisks2.Block"], "Drive").as_str() else {
        return false;
    };
    let drive = &all[path];
    let nv = drive.get(NVME).is_some();
    let kind = if nv { NVME } else { ATA };
    let info = &drive[kind];
    if raw(info, "SmartUpdated").as_u64().unwrap_or(0) == 0 {
        return false;
    }
    if let Some(k) = raw(info, "SmartTemperature").as_f64().filter(|v| *v > 0.) {
        d.add("Temperature", format!("{:.0} °C", k - 273.15))
    }
    if nv {
        if let Some(hours) = raw(info, "SmartPowerOnHours").as_u64() {
            d.add("Power-on time", format!("{hours} h"));
        }
        if let Some(list) = raw(info, "SmartCriticalWarning").as_array() {
            let warnings = list
                .iter()
                .filter_map(Json::as_str)
                .collect::<Vec<_>>()
                .join(", ");
            d.add(
                "Critical warnings",
                if list.is_empty() {
                    "None".into()
                } else {
                    warnings
                },
            );
        }
        if let Some(attributes) = dbus(h, path, kind, "SmartGetAttributes", &["a{sv}", "0"]) {
            for (key, title, unit) in [
                ("percent_used", "Endurance consumed", "%"),
                ("media_errors", "Media errors", ""),
                ("total_data_written", "Data written", " TB"),
            ] {
                if let Some(mut v) = raw(&attributes, key).as_f64() {
                    if key == "total_data_written" {
                        v /= 1e12
                    }
                    d.add(
                        title,
                        if key == "total_data_written" {
                            format!("{v:.2}{unit}")
                        } else {
                            format!("{v:.0}{unit}")
                        },
                    );
                }
            }
        }
    } else {
        if let Some(bad) = raw(info, "SmartFailing").as_bool() {
            d.add("SMART", if bad { "Failing" } else { "Passed" })
        }
        if let Some(seconds) = raw(info, "SmartPowerOnSeconds").as_u64() {
            d.add("Power-on time", format!("{} h", seconds / 3600))
        }
    }
    d.rows.len() > 1
}
fn smart(d: &mut Device, j: &Json) -> bool {
    let start = d.rows.len();
    if let Some(passed) = j["smart_status"]["passed"].as_bool() {
        d.add("SMART", if passed { "Passed" } else { "Failing" })
    }
    if let Some(c) = j["temperature"]["current"].as_f64() {
        d.add("Temperature", format!("{c} °C"))
    }
    let nv = &j["nvme_smart_health_information_log"];
    for (key, title, unit) in [
        ("percentage_used", "Endurance consumed", "%"),
        ("media_errors", "Media errors", ""),
        ("critical_warning", "Critical warning bits", ""),
    ] {
        if let Some(n) = nv[key].as_u64() {
            d.add(title, format!("{n}{unit}"))
        }
    }
    if let Some(n) = nv["data_units_written"].as_f64() {
        d.add("Data written", format!("{:.2} TB", n * 512000. / 1e12))
    }
    if let Some(hours) = j["power_on_time"]["hours"]
        .as_u64()
        .or_else(|| nv["power_on_hours"].as_u64())
    {
        d.add("Power-on time", format!("{hours} h"))
    }
    d.rows.len() > start
}
fn smart_fallback(h: &impl Host, id: &str, extra: &mut Device) -> bool {
    h.run("smartctl", &["-a", "-j", &format!("/dev/{id}")])
        .ok()
        .and_then(|v| serde_json::from_str(&v).ok())
        .is_some_and(|j| smart(extra, &j))
}
pub fn drives(h: &impl Host, use_smart: bool) -> Vec<Device> {
    let all = dbus(
        h,
        "/org/freedesktop/UDisks2",
        "org.freedesktop.DBus.ObjectManager",
        "GetManagedObjects",
        &[],
    )
    .unwrap_or_default();
    let mut result = Vec::new();
    for id in h.list("/sys/block") {
        if !["sd", "nvme", "mmcblk", "vd", "hd"]
            .iter()
            .any(|p| id.starts_with(p))
            || !id.bytes().all(|c| c.is_ascii_alphanumeric())
            || id.contains("boot")
            || id.contains("rpmb")
        {
            continue;
        }
        let dir = format!("/sys/block/{id}");
        let Some(size) = h.num(&format!("{dir}/size")).filter(|v| *v > 0.) else {
            continue;
        };
        let name = h
            .read(&format!("{dir}/device/model"))
            .or_else(|| h.read(&format!("{dir}/device/name")))
            .unwrap_or_else(|| id.clone());
        let mut d = Device {
            name,
            id,
            ..Device::default()
        };
        d.add("Physical capacity", format!("{:.1} GiB", size / 2097152.));
        let available = udisks(h, &all, &mut d);
        let mut extra = Device::default();
        let fallback = use_smart && smart_fallback(h, &d.id, &mut extra);
        if available || fallback {
            let before = d.rows.len();
            for (key, value) in extra.rows {
                if !d.rows.iter().any(|(k, _)| *k == key) {
                    d.add(&key, value);
                }
            }
            let source = if !available {
                "smartctl"
            } else if before < d.rows.len() {
                "UDisks2 + smartctl"
            } else {
                "UDisks2"
            };
            d.add("Source", source);
        } else {
            d.add(
                "SMART",
                if use_smart {
                    "Unavailable · check drive support and permissions"
                } else {
                    "Unavailable via UDisks2 · optional --smartctl"
                },
            );
            for sub in h.list(&format!("{dir}/device/hwmon")) {
                if let Some(temp) = h.num(&format!("{dir}/device/hwmon/{sub}/temp1_input")) {
                    d.add("Temperature", format!("{:.0} °C", temp / 1000.));
                    break;
                }
            }
        }
        result.push(d)
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn matched_units_only() {
        let mut h = Fixture::default();
        for (k, v) in [
            ("type", "Battery"),
            ("capacity", "40"),
            ("energy_full", "48000000"),
            ("charge_full_design", "4500000"),
        ] {
            h.0.insert(format!("/sys/class/power_supply/BAT0/{k}"), v.into());
        }
        assert!(batteries(&h)[0].rows[2].1.contains("Unavailable"));
        h.0.insert(
            "/sys/class/power_supply/BAT0/energy_full_design".into(),
            "60000000".into(),
        );
        let b = &batteries(&h)[0];
        assert_eq!(b.level, Some(40.));
        assert_eq!(b.rows[4].1, "80.0%");
    }
    #[test]
    fn wear_can_exceed_one_hundred() {
        let mut d = Device::default();
        assert!(smart(
            &mut d,
            &serde_json::json!({"nvme_smart_health_information_log":{"percentage_used":102}})
        ));
        assert_eq!(d.rows[0].1, "102%");
    }
    #[test]
    fn separate_physical_drives() {
        let mut h = Fixture::default();
        for id in ["nvme0n1", "sda", "loop0", "dm-1"] {
            h.0.insert(format!("/sys/block/{id}/size"), "10000".into());
        }
        assert_eq!(drives(&h, false).len(), 2);
        assert!(batteries(&h).is_empty())
    }

    #[test]
    fn udisks_nvme_units() {
        struct Mock;
        impl Host for Mock {
            fn read(&self, _: &str) -> Option<String> {
                None
            }
            fn list(&self, _: &str) -> Vec<String> {
                vec![]
            }
            fn run(&self, _: &str, args: &[&str]) -> Result<String, String> {
                assert!(args.contains(&"SmartGetAttributes"));
                Ok(serde_json::json!({"data":[{"total_data_written":{"data":2100000000000_u64},"percent_used":{"data":6}}]}).to_string())
            }
        }
        let all = serde_json::json!({
            "/org/freedesktop/UDisks2/block_devices/nvme0n1":{"org.freedesktop.UDisks2.Block":{"Drive":{"data":"/fixture"}}},
            "/fixture":{"org.freedesktop.UDisks2.NVMe.Controller":{"SmartUpdated":{"data":100},"SmartPowerOnHours":{"data":456},"SmartTemperature":{"data":300}}}
        });
        let mut d = Device {
            id: "nvme0n1".into(),
            ..Default::default()
        };
        assert!(udisks(&Mock, &all, &mut d));
        for (key, v) in [
            ("Temperature", "27 °C"),
            ("Power-on time", "456 h"),
            ("Endurance consumed", "6%"),
            ("Data written", "2.10 TB"),
        ] {
            assert!(d.rows.contains(&(key.into(), v.into())));
        }
    }
}
