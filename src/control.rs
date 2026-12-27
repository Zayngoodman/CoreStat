use crate::{
    guard::{self, Guard, Result},
    host::*,
    monitor::Snapshot,
};
use std::{f64::consts::TAU, time::Duration};

#[derive(Debug, Clone)]
pub struct Lights {
    pub colors: [String; 4],
    pub brightness: u8,
    pub speed: u8,
    pub effect: usize,
    pub reverse: bool,
}
impl Default for Lights {
    fn default() -> Self {
        Self {
            colors: ["ff0000", "00ff00", "0000ff", "ffffff"].map(str::to_owned),
            brightness: 100,
            speed: 4,
            effect: 0,
            reverse: false,
        }
    }
}
pub(crate) fn rgb(text: &str) -> Result<[u8; 3]> {
    let hex = text.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if hex.len() != 6 || !hex.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Use six hex digits per zone".into());
    }
    Ok([0, 2, 4].map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap_or_default()))
}
fn rainbow(hue: f64) -> [u8; 3] {
    [0., 4., 2.]
        .map(|k| ((((hue * 6. + k).rem_euclid(6.) - 3.).abs() - 1.).clamp(0., 1.) * 255.) as u8)
}
impl Lights {
    fn payload(&self, phase: f64) -> Result<(&'static str, String)> {
        if self.brightness > 100 || !(1..=9).contains(&self.speed) || self.effect > 6 {
            return Err("Invalid lighting options".into());
        }
        let mut colors = [[0; 3]; 4];
        for (target, src) in colors.iter_mut().zip(&self.colors) {
            *target = rgb(src)?;
        }
        if self.effect >= 4 {
            let mode = [2, 4, 5][self.effect - 4];
            let direction = if mode == 4 {
                if self.reverse { 2 } else { 1 }
            } else {
                0
            };
            let [r, g, b] = colors[0];
            return Ok((
                EFFECT,
                format!(
                    "{mode},{},{},{direction},{r},{g},{b}",
                    self.speed, self.brightness
                ),
            ));
        }
        let shift = if self.reverse { -phase } else { phase };
        let mut pieces = Vec::new();
        for i in 0..4 {
            let [r, g, b] = match self.effect {
                1 => colors[i].map(|v| (v as f64 * (0.5 - 0.5 * (phase * TAU).cos())) as u8),
                2 => {
                    let p = (i as f64 + shift * 4.).rem_euclid(4.);
                    let index = p.floor() as usize % 4;
                    std::array::from_fn(|c| {
                        (colors[index][c] as f64 * (1. - p.fract())
                            + colors[(index + 1) % 4][c] as f64 * p.fract())
                            as u8
                    })
                }
                3 => rainbow(shift + i as f64 / 8.),
                _ => colors[i],
            };
            pieces.push(format!("{r:02x}{g:02x}{b:02x}"))
        }
        Ok((STATIC, format!("{},{}", pieces.join(","), self.brightness)))
    }
}
pub const CURVE: [(f64, f64); 5] = [(50., 30.), (60., 45.), (70., 60.), (78., 80.), (85., 100.)];
pub fn curve(t: f64) -> u8 {
    for pair in CURVE.windows(2) {
        let [(a, pa), (b, pb)] = [pair[0], pair[1]];
        if t <= b {
            return (pa + (t.max(a) - a) * (pb - pa) / (b - a)).round_ties_even() as u8;
        }
    }
    100
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Mode {
    Auto,
    Manual(u8, u8),
    Smart,
}
pub enum Action {
    Fan(Mode),
    Charge(bool),
    Profile(usize),
    Light(Lights),
    Quit,
}
pub trait Transport {
    fn fan(&mut self, setting: &str) -> Result<()>;
    fn write(&mut self, file: &str, value: &str) -> Result<()>;
    fn power(&mut self, mode: &str) -> Result<()>;
}
pub struct Live(pub Guard);
impl Transport for Live {
    fn fan(&mut self, setting: &str) -> Result<()> {
        self.0.send(setting)
    }
    fn write(&mut self, file: &str, value: &str) -> Result<()> {
        if !self.0.alive() {
            return Err("Watchdog stopped".into());
        }
        guard::write_node(file, value)?;
        if file == LIMIT {
            guard::verify(value, Linux.read(&acer(file)).as_deref())?
        }
        Ok(())
    }
    fn power(&mut self, mode: &str) -> Result<()> {
        if !self.0.alive() {
            return Err("Watchdog stopped".into());
        }
        let mut args = vec!["--system", "set-property"];
        args.extend(PPD);
        args.extend(["s", mode]);
        Linux.run("busctl", &args)?;
        guard::verify(mode, profile(&Linux).as_deref())
    }
}
pub struct Controller<T> {
    pub io: Option<T>,
    pub mode: Mode,
    reference: [f64; 2],
    animation: Option<Lights>,
    phase: f64,
}
fn temperatures(s: &Snapshot, now: Duration) -> Result<[f64; 2]> {
    let mut devices = s.gpus.iter().filter(|g| g.driver == "nvidia");
    let gpu = devices.next().ok_or("No supported NVIDIA sensor")?;
    if devices.next().is_some() {
        return Err("Ambiguous fan mapping for multiple NVIDIA devices".into());
    }
    if now.saturating_sub(gpu.sampled) >= Duration::from_secs(5)
        || now.saturating_sub(s.read_at) >= Duration::from_secs(5)
    {
        return Err("Stale sensor reading".into());
    }
    if gpu.state != "Active" {
        return Err(format!("GPU: {}", gpu.state));
    }
    let temps = [
        s.cpu_temp.ok_or("CPU temperature unavailable")?,
        gpu.temp.ok_or("GPU temperature unavailable")?,
    ];
    if temps
        .iter()
        .any(|v| !v.is_finite() || *v <= 0. || *v >= 90.)
    {
        return Err("Invalid temperature or 90 °C cutoff".into());
    }
    Ok(temps)
}
impl<T: Transport> Controller<T> {
    pub fn new(io: Option<T>) -> Self {
        Self {
            io,
            mode: Mode::Auto,
            reference: [0.; 2],
            animation: None,
            phase: 0.,
        }
    }
    fn device(&mut self) -> Result<&mut T> {
        self.io.as_mut().ok_or_else(|| "Read-only session".into())
    }
    fn fallback(&mut self, reason: String) -> Result<()> {
        self.mode = Mode::Auto;
        self.reference = [0.; 2];
        match self.device()?.fan("0,0") {
            Ok(()) => Err(format!("{reason} · restored Auto")),
            Err(e) => {
                self.io = None;
                Err(format!("{reason} · AUTO RESET FAILED: {e}"))
            }
        }
    }
    fn set_fan(&mut self, mode: Mode, s: &Snapshot, now: Duration) -> Result<()> {
        if mode == Mode::Auto {
            if let Err(e) = self.device()?.fan("0,0") {
                return self.fallback(e);
            }
            self.reference = [0.; 2];
            self.mode = Mode::Auto;
            return Ok(());
        }
        if !s.can_fan {
            return Err("Fan control unavailable or not writable".into());
        }
        let temps = temperatures(s, now)?;
        let (a, b) = match mode {
            Mode::Smart => {
                for (ref_temp, t) in self.reference.iter_mut().zip(temps) {
                    *ref_temp = ref_temp.min(t + 4.).max(t);
                }
                let [a, b] = self.reference.map(curve);
                (a, b)
            }
            Mode::Manual(a, b) if (30..=100).contains(&a) && (30..=100).contains(&b) => {
                self.reference = [0.; 2];
                (a, b)
            }
            _ => return Err("Choose a fan speed from 30 to 100%".into()),
        };
        if let Err(e) = self.device()?.fan(&format!("{a},{b}")) {
            return self.fallback(e);
        }
        self.mode = mode;
        Ok(())
    }
    pub fn tick(&mut self, s: &Snapshot, now: Duration) -> Result<()> {
        if self.io.is_none() {
            return Ok(());
        }
        if self.mode == Mode::Auto {
            if let Err(e) = self.device()?.fan("idle") {
                self.io = None;
                return Err(e);
            }
            return Ok(());
        }
        if let Err(e) = temperatures(s, now) {
            return self.fallback(e);
        }
        if !s.can_fan {
            return self.fallback("Lost fan access".into());
        }
        self.set_fan(self.mode, s, now)
    }
    fn light(&mut self, c: Lights) -> Result<()> {
        let (path, data) = c.payload(0.)?;
        self.animation = None;
        self.device()?.write(path, &data)?;
        self.phase = 0.;
        if (1..=3).contains(&c.effect) {
            self.animation = Some(c)
        }
        Ok(())
    }
    pub fn frame(&mut self) -> Result<()> {
        let Some(c) = &self.animation else {
            return Ok(());
        };
        self.phase = (self.phase + 0.008 * c.speed as f64) % 1.;
        let (path, data) = c.payload(self.phase)?;
        if let Err(e) = self.device().and_then(|d| d.write(path, &data)) {
            self.animation = None;
            return Err(e);
        }
        Ok(())
    }
    pub fn dispatch(
        &mut self,
        action: Action,
        s: &Snapshot,
        clock: impl Fn() -> Duration,
    ) -> Result<()> {
        self.device()?;
        match action {
            Action::Fan(mode) => self.set_fan(mode, s, clock()),
            Action::Charge(on) if s.can_limit => {
                self.device()?.write(LIMIT, if on { "1" } else { "0" })
            }
            Action::Light(c) if s.can_light => self.light(c),
            Action::Profile(i) if i < 3 => {
                if !s.can_fan || !s.can_light || s.profile.is_empty() {
                    return Err("Profile needs fan, keyboard and power access".into());
                }
                let (power, mode, color, b) = match i {
                    0 => {
                        temperatures(s, clock())?;
                        ("performance", Mode::Smart, "ff0000", 100)
                    }
                    1 => ("balanced", Mode::Auto, "ffffff", 60),
                    _ => ("power-saver", Mode::Auto, "ffffff", 0),
                };
                self.device()?.power(power)?;
                self.set_fan(mode, s, clock())
                    .map_err(|e| format!("Power changed, fan step failed: {e}"))?;
                self.light(Lights {
                    colors: std::array::from_fn(|_| color.into()),
                    brightness: b,
                    ..Default::default()
                })
                .map_err(|e| format!("Power and fans changed, RGB failed: {e}"))
            }
            _ => Err("Control unavailable. Check support and permissions.".into()),
        }
    }
    pub fn shutdown(&mut self) -> Result<()> {
        if self.io.is_none() {
            return Ok(());
        }
        if self.mode != Mode::Auto {
            self.device()?.fan("0,0")?;
            self.mode = Mode::Auto
        }
        if let Some(mut c) = self.animation.take() {
            c.effect = 0;
            self.light(c)?
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::monitor::Gpu;
    #[derive(Default)]
    struct Fake {
        writes: Vec<String>,
        deny: bool,
    }
    impl Transport for Fake {
        fn fan(&mut self, v: &str) -> Result<()> {
            self.writes.push(v.into());
            if self.deny && v != "0,0" {
                return Err("Rejected".into());
            }
            Ok(())
        }
        fn write(&mut self, _: &str, v: &str) -> Result<()> {
            self.writes.push(v.into());
            Ok(())
        }
        fn power(&mut self, _: &str) -> Result<()> {
            Err("Profile rejected".into())
        }
    }
    fn sample() -> Snapshot {
        Snapshot {
            cpu_temp: Some(60.),
            gpus: vec![Gpu {
                driver: "nvidia".into(),
                state: "Active".into(),
                temp: Some(55.),
                ..Default::default()
            }],
            profile: "balanced".into(),
            can_fan: true,
            can_light: true,
            can_limit: true,
            ..Default::default()
        }
    }
    fn zero() -> Duration {
        Duration::ZERO
    }
    #[test]
    fn curve_parity_and_reset() {
        let mut c = Controller::new(Some(Fake::default()));
        let mut s = sample();
        assert_eq!(curve(53.), 34);
        c.dispatch(Action::Fan(Mode::Smart), &s, zero).unwrap();
        assert_eq!(c.io.as_ref().unwrap().writes, ["45,38"]);
        s.cpu_temp = Some(58.);
        c.tick(&s, zero()).unwrap();
        assert_eq!(c.io.as_ref().unwrap().writes.last().unwrap(), "45,38");
        s.cpu_temp = Some(90.);
        assert!(c.tick(&s, zero()).is_err());
        assert_eq!(c.io.unwrap().writes.last().unwrap(), "0,0");
    }
    #[test]
    fn missing_or_stale() {
        let mut s = sample();
        let mut c = Controller::new(Some(Fake::default()));
        assert!(c.set_fan(Mode::Smart, &s, Duration::from_secs(5)).is_err());
        s.gpus[0].state = "Asleep".into();
        s.gpus[0].temp = Some(0.);
        assert!(c.set_fan(Mode::Smart, &s, zero()).is_err());
        assert!(c.io.unwrap().writes.is_empty());
    }
    #[test]
    fn denied_and_profile_failure() {
        let s = sample();
        let mut c = Controller::new(Some(Fake {
            deny: true,
            ..Default::default()
        }));
        assert!(c.dispatch(Action::Profile(0), &s, zero).is_err());
        assert!(c.io.as_ref().unwrap().writes.is_empty());
        assert!(c.set_fan(Mode::Smart, &s, zero()).is_err());
        assert_eq!(c.mode, Mode::Auto);
        assert_eq!(c.io.unwrap().writes.last().unwrap(), "0,0");
    }
    #[test]
    fn read_only_disallows_all_writes() {
        let mut c = Controller::<Fake>::new(None);
        let s = sample();
        for a in [
            Action::Charge(true),
            Action::Profile(2),
            Action::Light(Lights::default()),
            Action::Fan(Mode::Auto),
        ] {
            assert!(c.dispatch(a, &s, zero).is_err())
        }
        c.tick(&s, zero()).unwrap();
        c.frame().unwrap();
        c.shutdown().unwrap();
        assert!(c.io.is_none())
    }
    #[test]
    fn lighting_protocol() {
        let mut c = Lights::default();
        assert_eq!(c.payload(0.).unwrap().1, "ff0000,00ff00,0000ff,ffffff,100");
        c.effect = 5;
        assert_eq!(c.payload(0.).unwrap().1, "4,4,100,1,255,0,0");
        c.colors[1] = "oops".into();
        assert!(c.payload(0.).is_err())
    }
}
