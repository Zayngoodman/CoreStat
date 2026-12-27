use crate::host::*;
use std::{
    collections::{HashMap, HashSet, VecDeque},
    time::Duration,
};

pub type Value = Option<f64>;
pub type Rows = Vec<(String, String)>;
pub fn val(v: Value, unit: &str) -> String {
    v.map(|x| format!("{x:.0}{unit}"))
        .unwrap_or_else(|| "—".into())
}
pub fn percent(used: f64, total: f64) -> Value {
    (total > 0.).then(|| (used / total * 100.).clamp(0., 100.))
}
pub fn history(series: &mut VecDeque<f32>, v: Value) {
    if series.len() >= 60 {
        series.pop_front();
    }
    series.push_back(v.unwrap_or(-1.) as f32);
}
#[derive(Default, Clone)]
pub struct Core {
    pub physical: Option<(u32, u32)>,
    pub name: String,
    pub load: Value,
    pub mhz: Value,
    pub temp: Value,
    pub low: Value,
    pub high: Value,
}
#[derive(Default, Clone)]
pub struct Gpu {
    pub id: String,
    pub name: String,
    pub driver: String,
    pub state: String,
    pub load: Value,
    pub temp: Value,
    pub used: Value,
    pub total: Value,
    pub more: Rows,
    pub series: VecDeque<f32>,
    pub sampled: Duration,
}
impl Gpu {
    fn nvidia(&mut self, line: &str) {
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() < 5 {
            self.state = "Incomplete response".into();
            return;
        }
        let number = |i: usize| {
            fields
                .get(i)?
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite() && *v >= 0.)
        };
        if !fields[0].is_empty() && fields[0] != "[N/A]" {
            self.name = fields[0].into()
        }
        self.load = number(1);
        self.temp = number(2);
        self.used = number(3);
        self.total = number(4);
        self.state = if self.temp.is_some() {
            "Active"
        } else {
            "Temperature unavailable"
        }
        .into();
        for (i, label, unit) in [
            (5, "Core clock", " MHz"),
            (6, "Memory clock", " MHz"),
            (7, "Power draw", " W"),
            (8, "Encoder", "%"),
            (9, "Decoder", "%"),
        ] {
            self.more.push((label.into(), val(number(i), unit)));
        }
        self.more.push((
            "Performance state".into(),
            fields.get(10).unwrap_or(&"—").to_string(),
        ));
    }
}
#[derive(Default, Clone)]
pub struct Snapshot {
    pub cpu: String,
    pub cpu_load: Value,
    pub cpu_temp: Value,
    pub cores: Vec<Core>,
    pub cpu_series: VecDeque<f32>,
    pub gpus: Vec<Gpu>,
    pub ram: Option<(f64, f64)>,
    pub space: Option<(f64, f64)>,
    pub fans: [Value; 2],
    pub charge_limit: Option<bool>,
    pub hardware: Rows,
    pub battery: Vec<crate::storage::Device>,
    pub drives: Vec<crate::storage::Device>,
    pub profile: String,
    pub fan_mode: String,
    pub message: String,
    pub read_at: Duration,
    pub can_fan: bool,
    pub can_light: bool,
    pub can_limit: bool,
}
#[derive(Default)]
pub struct Monitor {
    ticks: HashMap<String, (u64, u64)>,
    range: HashMap<String, (f64, f64)>,
    clients: HashMap<(String, String, String), u64>,
    last: Duration,
    names: HashMap<String, String>,
}
fn cpu_times(line: &str) -> Option<(u64, u64)> {
    let ticks: Vec<u64> = line
        .split_whitespace()
        .skip(1)
        .take(8)
        .map(str::parse)
        .collect::<Result<_, _>>()
        .ok()?;
    Some((
        ticks.iter().sum(),
        ticks.get(3)? + ticks.get(4).unwrap_or(&0),
    ))
}
fn delta(current: (u64, u64), old: (u64, u64)) -> Value {
    let total = current.0.checked_sub(old.0)?;
    let idle = current.1.checked_sub(old.1)?;
    if total == 0 || idle > total {
        return None;
    }
    percent((total - idle) as f64, total as f64)
}
fn field(text: &str, label: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.split_once(':'))
        .find(|(k, _)| k.trim() == label)
        .map(|(_, v)| v.trim().to_string())
}
fn children(h: &impl Host, p: &str, prefix: &str) -> Vec<String> {
    h.list(p)
        .iter()
        .filter(|s| s.starts_with(prefix))
        .map(|s| format!("{p}/{s}"))
        .collect()
}
fn memory(h: &impl Host) -> Option<(f64, f64)> {
    let data = h.read("/proc/meminfo")?;
    let value = |label: &str| {
        field(&data, label)?
            .split_whitespace()
            .next()?
            .parse::<f64>()
            .ok()
    };
    let total = value("MemTotal")?;
    Some((
        (total - value("MemAvailable")?) / 1048576.,
        total / 1048576.,
    ))
}
const PCI: &str = "/sys/bus/pci/devices";
fn pci_name(h: &impl Host, dir: &str, vendor: &str) -> Option<String> {
    let device = h.read(&format!("{dir}/device"))?;
    let list = ["/usr/share/hwdata/pci.ids", "/usr/share/misc/pci.ids"]
        .iter()
        .find_map(|p| h.read(p))?;
    let vendor = format!("{}  ", vendor.trim_start_matches("0x"));
    let device = format!("\t{}  ", device.trim_start_matches("0x"));
    for l in list.lines().skip_while(|l| !l.starts_with(&vendor)).skip(1) {
        if let Some(name) = l.strip_prefix(&device) {
            return Some(name.to_string());
        }
        if !l.starts_with(['\t', '#']) && !l.is_empty() {
            break;
        }
    }
    None
}
impl Monitor {
    fn cpu(&mut self, h: &impl Host, s: &mut Snapshot) {
        let mut sensors = HashMap::new();
        s.cpu_temp = None;
        for dir in children(h, "/sys/class/hwmon", "hwmon") {
            let name = h.read(&format!("{dir}/name")).unwrap_or_default();
            if !matches!(name.as_str(), "coretemp" | "k10temp" | "zenpower") {
                continue;
            }
            let mut package = "0".to_string();
            let mut local = Vec::new();
            for path in children(h, &dir, "temp") {
                let Some(base) = path.strip_suffix("_label") else {
                    continue;
                };
                let Some(label) = h.read(&path) else { continue };
                let Some(t) = h.num(&format!("{base}_input")).map(|v| v / 1000.) else {
                    continue;
                };
                if label.starts_with("Package") || matches!(label.as_str(), "Tctl" | "Tdie") {
                    if let Some(id) = label.strip_prefix("Package id ") {
                        package = id.into()
                    }
                    s.cpu_temp = Some(t.max(s.cpu_temp.unwrap_or(t)));
                } else if let Some(id) = label.strip_prefix("Core ") {
                    local.push((id.to_string(), t))
                }
            }
            for (id, t) in local {
                sensors.insert(format!("{package}/{id}"), t);
            }
        }
        let old = std::mem::take(&mut self.ticks);
        s.cpu_load = None;
        s.cores.clear();
        for line in h
            .read("/proc/stat")
            .unwrap_or_default()
            .lines()
            .filter(|l| l.starts_with("cpu"))
        {
            let Some(key) = line.split_whitespace().next() else {
                continue;
            };
            let Some(now) = cpu_times(line) else { continue };
            self.ticks.insert(key.into(), now);
            let load = old.get(key).and_then(|prev| delta(now, *prev));
            if key == "cpu" {
                s.cpu_load = load;
                continue;
            }
            let dir = format!("/sys/devices/system/cpu/{key}");
            let package = h
                .read(&format!("{dir}/topology/physical_package_id"))
                .unwrap_or_default();
            let core = h
                .read(&format!("{dir}/topology/core_id"))
                .unwrap_or_default();
            let physical = format!("{package}/{core}");
            let temp = sensors.get(&physical).copied();
            if let Some(t) = temp {
                let r = self.range.entry(physical.clone()).or_insert((t, t));
                r.0 = r.0.min(t);
                r.1 = r.1.max(t);
            }
            let range = self.range.get(&physical);
            let topology = package.parse::<u32>().ok().zip(core.parse::<u32>().ok());
            let suffix = topology
                .map(|(p, c)| format!("   ·   P{p}  C{c}"))
                .unwrap_or_default();
            s.cores.push(Core {
                physical: topology,
                name: format!("CPU {}{suffix}", &key[3..]),
                load,
                temp,
                mhz: h
                    .num(&format!("{dir}/cpufreq/scaling_cur_freq"))
                    .map(|x| x / 1000.),
                low: range.map(|r| r.0),
                high: range.map(|r| r.1),
            });
        }
        history(&mut s.cpu_series, s.cpu_load);
    }
    // fdinfo counters describe visible clients. Duplicated descriptors share a client ID.
    fn engines(&mut self, h: &impl Host) -> HashMap<(String, String), f64> {
        let now = h.now();
        let ns = now.saturating_sub(self.last).as_nanos() as f64;
        self.last = now;
        let old = std::mem::take(&mut self.clients);
        let mut totals = HashMap::new();
        for pid in h
            .list("/proc")
            .into_iter()
            .filter(|s| s.parse::<u32>().is_ok())
        {
            let dir = format!("/proc/{pid}/fdinfo");
            for path in children(h, &dir, "") {
                let Some(body) = h.read(&path) else { continue };
                if !body.contains("drm-engine-") {
                    continue;
                }
                let (Some(id), Some(client)) =
                    (field(&body, "drm-pdev"), field(&body, "drm-client-id"))
                else {
                    continue;
                };
                for l in body.lines() {
                    let Some((engine, v)) = l
                        .strip_prefix("drm-engine-")
                        .and_then(|l| l.split_once(':'))
                    else {
                        continue;
                    };
                    let Some(n) = v
                        .trim()
                        .strip_suffix(" ns")
                        .and_then(|x| x.parse::<u64>().ok())
                    else {
                        continue;
                    };
                    let key = (id.clone(), client.clone(), engine.to_owned());
                    if self.clients.insert(key.clone(), n).is_none()
                        && ns > 0.
                        && let Some(prev) = old.get(&key)
                    {
                        *totals.entry((id.clone(), engine.to_owned())).or_insert(0.) +=
                            100. * n.saturating_sub(*prev) as f64 / ns;
                    }
                }
            }
        }
        totals
    }
    fn graphics(&mut self, h: &impl Host, s: &mut Snapshot) {
        let prev = std::mem::take(&mut s.gpus);
        let mut chips = Vec::new();
        for id in h.list(PCI) {
            let dir = format!("{PCI}/{id}");
            if !h
                .read(&format!("{dir}/class"))
                .is_some_and(|v| v.starts_with("0x03"))
            {
                continue;
            }
            let vendor = h.read(&format!("{dir}/vendor")).unwrap_or_default();
            let driver = h
                .read(&format!("{dir}/uevent"))
                .unwrap_or_default()
                .lines()
                .find_map(|line| line.strip_prefix("DRIVER="))
                .unwrap_or_default()
                .to_owned();
            chips.push((id, dir, vendor, driver));
        }
        let engines = if chips.iter().any(|x| matches!(x.3.as_str(), "i915" | "xe")) {
            self.engines(h)
        } else {
            HashMap::new()
        };
        for (id, dir, vendor, driver) in chips {
            let title = match vendor.as_str() {
                "0x10de" => "NVIDIA",
                "0x8086" => "Intel",
                "0x1002" => "AMD",
                _ => "Display adapter",
            };
            let name = self
                .names
                .entry(id.clone())
                .or_insert_with(|| {
                    pci_name(h, &dir, &vendor).unwrap_or_else(|| format!("{title} · {id}"))
                })
                .clone();
            let mut gpu = Gpu {
                name,
                id: id.clone(),
                driver,
                ..Gpu::default()
            };
            if let Some(previous) = prev.iter().find(|x| x.id == id) {
                gpu.series = previous.series.clone()
            }
            let power = h
                .read(&format!("{dir}/power/runtime_status"))
                .unwrap_or_default();
            if matches!(power.as_str(), "suspended" | "suspending" | "resuming") {
                gpu.state = "Asleep".into();
            } else if vendor == "0x10de" {
                if power != "active" && power != "unsupported" {
                    gpu.state = "Unknown power state".into()
                } else {
                    let query = "--query-gpu=name,utilization.gpu,temperature.gpu,memory.used,memory.total,clocks.current.graphics,clocks.current.memory,power.draw,utilization.encoder,utilization.decoder,pstate";
                    let query_gpu = |fields: &str| {
                        h.run(
                            "nvidia-smi",
                            &["-i", &id, fields, "--format=csv,noheader,nounits"],
                        )
                    };
                    // Some driver releases reject the whole query for one unsupported field.
                    let result=query_gpu(query).or_else(|error|{
                        if !error.contains("failed") || h.read(&format!("{dir}/power/runtime_status")).as_deref()!=Some("active"){return Err(error);}
                        query_gpu("--query-gpu=name,utilization.gpu,temperature.gpu,memory.used,memory.total")
                    });
                    match result {
                        Ok(v) => {
                            gpu.nvidia(v.lines().next().unwrap_or_default());
                            self.names.insert(id.clone(), gpu.name.clone());
                        }
                        Err(e) => gpu.state = e,
                    }
                }
            } else {
                for d in children(h, &format!("{dir}/hwmon"), "hwmon") {
                    gpu.temp = h.num(&format!("{d}/temp1_input")).map(|v| v / 1000.);
                    if gpu.temp.is_some() {
                        break;
                    }
                }
                gpu.load = h.num(&format!("{dir}/gpu_busy_percent"));
                gpu.used = h
                    .num(&format!("{dir}/mem_info_vram_used"))
                    .map(|v| v / 1048576.);
                gpu.total = h
                    .num(&format!("{dir}/mem_info_vram_total"))
                    .map(|v| v / 1048576.);
                for ((pci, engine), usage) in &engines {
                    if pci == &id {
                        gpu.more.push((
                            format!("{engine} · visible clients"),
                            format!("{usage:.1}%"),
                        ));
                    }
                }
                gpu.more.sort();
                gpu.state = if gpu.load.is_some() {
                    "Active"
                } else if gpu.more.is_empty() {
                    "No utilization data"
                } else {
                    "Visible engines only"
                }
                .into();
            }
            gpu.sampled = h.now();
            history(
                &mut gpu.series,
                gpu.load
                    .or_else(|| engines.get(&(id, "render".into())).copied()),
            );
            s.gpus.push(gpu);
        }
        s.gpus.sort_by_key(|g| g.driver != "nvidia");
    }
    pub fn update(&mut self, h: &impl Host, s: &mut Snapshot) {
        s.read_at = h.now();
        self.cpu(h, s);
        s.cpu = field(&h.read("/proc/cpuinfo").unwrap_or_default(), "model name")
            .unwrap_or_else(|| "Processor".into())
            .replace("(R)", "")
            .replace("(TM)", "")
            .replace(" CPU ", " ");
        s.ram = memory(h);
        s.space = h.space();
        let mut dirs = children(h, &acer("hwmon"), "hwmon");
        dirs.extend(
            children(h, "/sys/class/hwmon", "hwmon")
                .into_iter()
                .filter(|d| {
                    h.read(&format!("{d}/name"))
                        .is_some_and(|n| n.contains("acer") || n.contains("linuwu"))
                }),
        );
        s.fans = [1, 2].map(|i| {
            dirs.iter()
                .find_map(|d| h.num(&format!("{d}/fan{i}_input")))
        });
        s.charge_limit = match h.read(&acer(LIMIT)).as_deref() {
            Some("1") => Some(true),
            Some("0") => Some(false),
            _ => None,
        };
        s.fan_mode = h.read(&acer(FAN)).unwrap_or_default();
        self.graphics(h, s);
    }
}
pub fn inventory(h: &impl Host, s: &Snapshot) -> Rows {
    let mut rows = Vec::new();
    for (name, path) in [
        ("Manufacturer", "sys/class/dmi/id/sys_vendor"),
        ("Laptop", "sys/class/dmi/id/product_name"),
        ("Motherboard", "sys/class/dmi/id/board_name"),
        ("BIOS", "sys/class/dmi/id/bios_version"),
        ("Kernel", "proc/sys/kernel/osrelease"),
    ] {
        if let Some(value) = h.read(&format!("/{path}")) {
            rows.push((name.to_owned(), value))
        }
    }
    if let Some(os) = h.read("/etc/os-release").and_then(|v| {
        v.lines().find_map(|l| {
            l.strip_prefix("PRETTY_NAME=")
                .map(|x| x.trim_matches('"').to_owned())
        })
    }) {
        rows.push(("Operating system".into(), os))
    }
    rows.push(("Processor".into(), s.cpu.clone()));
    let physical = s
        .cores
        .iter()
        .map(|c| c.physical)
        .collect::<Option<HashSet<_>>>();
    let threads = s.cores.len();
    let count = match physical {
        Some(set) if threads > 0 => format!("{} physical · {} logical", set.len(), threads),
        _ if threads > 0 => format!("{threads} logical CPUs · physical topology unavailable"),
        _ => "Unavailable".to_string(),
    };
    rows.push(("CPU topology".into(), count));
    if let Some((_, total)) = s.ram {
        rows.push(("Usable memory".into(), format!("{total:.2} GiB")))
    }
    for g in &s.gpus {
        rows.push((format!("GPU · {}", g.driver), g.name.clone()))
    }
    for d in s.drives.iter().chain(s.battery.iter()) {
        rows.push((d.id.clone(), d.name.clone()))
    }
    rows
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn partial_gpu_output() {
        let mut g = Gpu::default();
        g.nvidia("RTX, 0, 63, N/A, 6144, 1100, [N/A], 15, 2, 0, P2");
        assert_eq!(g.temp, Some(63.));
        assert_eq!(g.used, None);
        assert_eq!(g.load, Some(0.));
    }
    #[test]
    fn offline_and_reset() {
        assert_eq!(delta((2, 2), (50, 8)), None);
        assert_eq!(delta((110, 45), (100, 40)), Some(50.));
        assert_eq!(delta((1, 1), (1, 1)), None)
    }
    #[test]
    fn sleeping_second_gpu() {
        let mut h = Fixture::default();
        for id in ["0000:00:02.0", "0000:01:00.0"] {
            for (k, v) in [
                ("class", "0x030000"),
                ("uevent", "DRIVER=nvidia\nPCI_CLASS=30000"),
                ("vendor", "0x10de"),
                ("power/runtime_status", "suspended"),
            ] {
                h.0.insert(format!("{PCI}/{id}/{k}"), v.into());
            }
        }
        let mut s = Snapshot::default();
        Monitor::default().update(&h, &mut s);
        assert_eq!(s.gpus.len(), 2);
        assert_eq!(s.gpus[0].driver, "nvidia");
        assert!(
            s.gpus
                .iter()
                .all(|g| g.state == "Asleep" && g.temp.is_none())
        );
    }

    #[test]
    fn missing_topology_does_not_invent_a_core() {
        let mut h = Fixture::default();
        h.0.insert(
            "/proc/stat".into(),
            "cpu 1 2 3 4\ncpu0 1 2 3 4\ncpu1 0 0 0 0".into(),
        );
        let mut s = Snapshot::default();
        Monitor::default().update(&h, &mut s);
        assert_eq!(s.cores.len(), 2);
        assert!(
            inventory(&h, &s)
                .iter()
                .any(|(_, value)| value.starts_with("2 logical CPUs"))
        );
    }
}
