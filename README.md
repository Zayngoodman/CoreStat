<h1 align="center">CoreStat</h1>
<p align="center">Linux system monitoring and optional hardware controls for Acer Nitro laptops</p>

<p align="center">
  <a href="https://github.com/Zayngoodman/CoreStat/releases/tag/v0.1.5"><img alt="Pre-release v0.1.5" src="https://img.shields.io/badge/pre--release-v0.1.5-f57846?style=flat-square"></a>
  <a href="https://github.com/Zayngoodman/CoreStat/actions/workflows/ci.yml"><img alt="Linux desktop CI" src="https://github.com/Zayngoodman/CoreStat/actions/workflows/ci.yml/badge.svg?branch=main"></a>
  <img alt="Linux x86-64" src="https://img.shields.io/badge/Linux-x86__64-35363a?style=flat-square">
  <img alt="Rust and Slint" src="https://img.shields.io/badge/Rust-Slint-35363a?style=flat-square">
  <a href="LICENSE"><img alt="License GPL v3.0" src="https://img.shields.io/badge/License-GPLv3-f57846?style=flat-square"></a>
</p>

<p align="center">
  <a href="https://github.com/Zayngoodman/CoreStat/releases/download/v0.1.5/CoreStat-0.1.5-Linux-x86_64.tar.gz"><strong>Download for Linux x86-64</strong></a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#screenshots">Screenshots</a> ·
  <a href="https://github.com/Zayngoodman/CoreStat/issues">Report an issue</a>
</p>

<p align="center">
  <img src="docs/home.png" width="660" alt="CoreStat dashboard with CPU and GPU temperature gauges, memory use, storage and quick profiles">
  <br><sub>Dashboard in demo mode · All screenshots use simulated readings.</sub>
</p>

CoreStat opens in **read-only mode**. Check temperatures, fan speeds and memory usage at a glance, then open a card to inspect individual CPU threads, graphics adapters or drive health. On compatible Acer Nitro laptops, you can also adjust the fans, four-zone keyboard lighting and charging limit.

## Project Purpose & AI Disclosure

CoreStat was created to address my personal need for a Linux
application that allows me to monitor my laptop's hardware,
control fan speeds, and customize keyboard lighting.

I decided to share this project publicly in the hope that it
may help other Linux users who face similar challenges,
particularly those using Acer Nitro laptops.

### AI-Assisted Development

The source code of this project was generated using
Anthropic's Claude and OpenAI's ChatGPT.

My contributions include:

- Identifying problems and defining software requirements.
- Determining features and functionality.
- Directing the visual design and user experience.
- Testing the application on physical hardware.
- Identifying bugs and evaluating application behavior.
- Guiding revisions and improvements.
- Managing the repository and software releases.

This project is not intended to serve as a demonstration
of my independent programming abilities or as a personal
programming portfolio.

Its primary purpose is to provide a practical solution
and contribute something useful to the Linux community.

## Quick start

Download the [prebuilt archive](https://github.com/Zayngoodman/CoreStat/releases/download/v0.1.5/CoreStat-0.1.5-Linux-x86_64.tar.gz) from the [v0.1.5 pre-release](https://github.com/Zayngoodman/CoreStat/releases/tag/v0.1.5). Choose the file whose name begins with **CoreStat-0.1.5-Linux**. The automatic source archives require a build.

Extract the archive in your file manager. Open a terminal inside the extracted **CoreStat-0.1.5** folder and run the following command as your desktop user.

```sh
./corestat --read-only
```

- **First run** — The binary runs directly from the extracted folder. Rust is only needed to build from source.
- **Preview** — Use `./corestat --demo` to explore the UI with sample data.
- **Existing installation** — The bundled `update.sh` is for [upgrading earlier releases](#updating-an-existing-per-user-installation).
- **Hardware controls** — Read [Before enabling controls](#before-enabling-controls) before using `--enable-controls`. Supported Acer controls require Linuwu-Sense and appropriate device permissions.

Closing the window may leave CoreStat running in the tray. Choose **Quit** before changing modes. Opening a second copy brings the existing window forward.

## Compatibility

| Component | Details |
| --- | --- |
| Prebuilt binary | Linux x86-64, glibc 2.39 or later, Wayland or X11, private XDG runtime directory |
| Reference laptop | Acer Nitro AN515-55, Intel Core i7-10750H, NVIDIA GeForce GTX 1660 Ti |
| Reference desktop | Fedora Linux 45, KDE Plasma |
| Window | Fixed 800 × 768 logical pixels plus desktop decorations |

Available readings vary by device, driver and permissions. The reference configuration is the system used for hands-on testing. Other models may expose fewer sensors or controls.

## Screenshots

Click a screenshot to see the full-size image.

| CPU threads and temperatures | NVIDIA telemetry |
| --- | --- |
| [![CPU monitor](docs/cpu.png)](docs/cpu.png) | [![GPU monitor](docs/gpu.png)](docs/gpu.png) |
| **Battery health and charge limit** | **Four-zone keyboard lighting** |
| [![Battery](docs/battery.png)](docs/battery.png) | [![Keyboard color picker](docs/keyboard.png)](docs/keyboard.png) |

<details>
<summary>Hardware inventory, Intel engine activity and About</summary>

| Hardware | Intel graphics | About |
| --- | --- | --- |
| ![Inventory](docs/hardware.png) | ![Visible client activity](docs/engines.png) | ![About](docs/about.png) |

</details>

## Feature map

| View | Data and controls |
| --- | --- |
| Home | Package temperature, CPU load, primary GPU, RAM, home filesystem, CPU heat status and quick profiles |
| Fans | CPU and GPU tachometers, Auto, Max, two 30–100% sliders, Smart Curve and the response chart |
| Keyboard | Four selectable zones or All zones, twelve presets, HSV picker, optional HEX entry, brightness, speed, direction and six effects |
| Battery | Battery model, Linux device ID, charge, status, full and design capacities, cycles, voltage and an optional 80% charging limit |
| Hardware | Grouped system and firmware, processor and memory, graphics, drives and batteries |
| CPU monitor | Total load, package temperature, hottest core, mean clock and aligned per-thread readings with session temperature ranges |
| GPU monitor | Device switcher, PCI address, driver, GPU load, VRAM, clocks, power, encoder/decoder counters and visible Intel engines |
| Storage health | Physical drives, SMART status and warnings, temperature, estimated endurance consumed, power-on time, media errors and written data where available |
| About | App version, GitHub profile link and Slint attribution |

Click a Home card or use Hardware to reach the detailed monitors. Hover over a sidebar icon to show its name. CPU and GPU graphs retain up to 60 samples. Host metrics target one second, power and battery five seconds, and drive health one minute. Slow queries run off the UI thread. Unsupported values appear as a dash or an explanatory state.

<details>
<summary>How to edit keyboard lighting</summary>

Select a keyboard zone or **All zones** and then choose a swatch or drag the hue strip and the saturation/value field. The four HEX fields also accept six digits with an optional leading #. Editing one field targets that zone. The editor changes only the preview until you apply a setting. To send a fixed color scheme use **Set static colors**. A read-only or demo session allows previewing colors only. See the control checklist below to enable device actions.

</details>

<details>
<summary>How to interpret readings</summary>

- Battery health uses full capacity divided by positive design capacity in matching units. The current charge level and the charging threshold have separate displays.
- The home card reports space on the filesystem containing your home folder. Open Storage health for physical device data. NVMe endurance consumed can exceed 100%. It is a vendor estimate. SATA wear fields vary by manufacturer.
- CPU load is calculated from differences between consecutive Linux counters. Threads sharing a physical core may show the same temperature. Frequency is reported by the CPU frequency policy. Missing topology is left unknown.
- Intel engine counters describe readable DRM clients. Concurrent clients may sum above 100%. The render chart is capped at 100%. NVIDIA readings are device-level metrics. Individual CUDA-core usage is unavailable. The app skips NVIDIA polling while the PCI runtime state reports suspension.
- The 7000 RPM fan scale is a display reference inherited from the Python version. The numeric reading comes from the tachometer. The 90 °C cutoff and curve are inherited application settings, not a hardware safety rating.

</details>

## Optional integrations

| Integration | Needed for |
| --- | --- |
| [Linuwu-Sense](https://github.com/0x7375646F/Linuwu-Sense) | Supported Acer fan controls, four-zone RGB and charging limiter. Reuse a working installation. Driver compilation and DKMS remain separate from Cargo. |
| NVIDIA driver and nvidia-smi | Telemetry for active supported NVIDIA GPUs |
| Linux hwmon, cpufreq, procfs and sysfs | Temperatures, clocks, basic monitoring, device discovery |
| busctl plus a compatible PowerProfiles service | Gaming, Balance and Silent power settings |
| UDisks2 on the system bus | SMART readings where supported and accessible |
| smartmontools | Supplemental smartctl JSON queries with the optional flag |
| PCI ID database | More descriptive display adapter names |
| KDE status notifier host and user bus | System tray, profiles, show, autostart and quit |

The app never installs drivers, edits device permissions, or requests elevated privileges. Unsupported functions stay unavailable. SMART access depends on local policy. Do not grant broad access to disks or sysfs.

## Before enabling controls

1. Start with the read-only build. Compare CPU, GPU, temperatures and RPM with trusted tools on the same machine. Check that the two fan readings map to the expected Acer sensors. Confirm that a sleeping GPU is identified without forcing it awake.
2. Quit the Python panel through its tray and close any other fan controller. Keep the original app and launcher available for rollback. The Rust controller uses the legacy lock filename as an extra check. Independent tools might ignore it.
3. Check that the installed Linuwu-Sense driver supports the **nitro_sense** interface and exposes the expected controls to your user. The app checks an allowlist of paths under the Acer platform module.
4. Only after those checks, launch with `--enable-controls`. Begin with Auto. Verify fan mode readback and RPM. Check charging and keyboard settings individually. If a command fails, inspect the warning and restore automatic control. Do not deliberately overheat a laptop to test a threshold.

Smart Curve interpolates 50 °C → 30%, 60 °C → 45%, 70 °C → 60%, 78 °C → 80% and 85 °C → 100%. Cooling uses 4 °C hysteresis. Manual and curve modes require current CPU and NVIDIA temperatures and an independent guard process. The port conservatively declines non-Auto modes during GPU sleep, ambiguous NVIDIA mapping, sensor failure, stale readings or a temperature of at least 90 °C. That also affects the Gaming shortcut.

The guard requests firmware Auto on loss of the control pipe or ten seconds without a heartbeat while it owns active fan control. The app also monitors UI responsiveness. A reset is best effort and can fail if the driver, permissions or process are lost. Never rely on an application as the only thermal protection. On a reset warning, stop applying manual settings and verify the firmware state.

| Profile | Power | Fan | Keyboard |
| --- | --- | --- | --- |
| Gaming | Performance | Smart Curve | Red at 100% |
| Balance | Balanced | Auto | White at 60% |
| Silent | Power saver | Auto | Off |

A rejected power request stops dependent steps. Later failures report partial application. The app restores Auto on a normal exit from active fan control and stops software RGB animation. Battery limits, power mode and static colors can persist. Restore the settings you want before switching back.

## Launch options

| Command | Purpose |
| --- | --- |
| `./corestat --demo` | Browse synthetic data without polling hardware. The preview is labeled. |
| `./corestat --diagnostics` | Print a short read-only inventory in the terminal and exit. |
| `./corestat --read-only --smartctl` | Also request SMART readings using the installed smartctl command, if permitted. |
| `./corestat --tray` | Start hidden when a compatible KDE tray host is detected. |
| `./corestat --enable-controls` | Opt into hardware writes for this run only. Review the control checklist first. |
| `./corestat --enable-controls --restore-curve` | Read the old NitroPanel curve preference and attempt Smart Curve if it was enabled and sensor checks pass. This can immediately change fan speeds. |

## Updating an existing per-user installation

The 0.1.5 Linux x86-64 archive includes the compiled program, a version-specific updater, this source tree and dependency notices. Choose **Quit** from the tray before running `bash update.sh` in the extracted directory. The updater verifies the original release, saves the previous executable under the XDG state directory, and replaces only the binary in `~/.local/opt/corestat`. To restore the previously installed 0.1.1, 0.1.2, 0.1.3 or 0.1.4 build, quit the app and run `bash update.sh --rollback`. Both actions preserve the desktop launcher and the login preference. The previous 0.1.1 installer is specific to that release.

## Resolving a controller lock

Close the current Rust window with **Quit CoreStat** in its sidebar. Run `./corestat --check-lock` from the new release directory. The check does not modify the file. The Python panel can be hidden while its tray icon and background process are still running.

| Result | Action |
| --- | --- |
| Free | Close any other fan utilities. Review the control checklist and launch `./corestat --enable-controls` if ready. |
| Busy: Python lock | Try `./corestat --show-legacy` to request the original window, then choose **Quit** from its tray menu. Run the check again. |
| Busy: CoreStat guard | Quit the other CoreStat instance from its sidebar or tray. Wait a few seconds and check again. |
| Busy: system lock or unverified | Stay read-only. Check the reported PID and KDE Autostart. Do not remove a live lock or force-stop the watchdog. |
| Stale | Once other controllers are closed, `./corestat --enable-controls` will revalidate the record and reuse the existing file under an exclusive lock. |

Lock recovery is limited to a local, regular file owned by the current user, a recognized Python or CoreStat record, a missing PID and a free native file lock. A reused PID or conflicting identity leaves the controls disabled. CoreStat rechecks the record and inode before claiming it. It never signals the process to terminate or forcibly removes the old application's lock. A normal guard exit releases its own lock. The legacy launcher and login entries are preserved.

## Build on Fedora

The source project uses the stable Rust toolchain, Cargo, a C linker and Fontconfig development files. Slint 1.19.1 is pinned in the manifest. The code uses the Winit backend and the software renderer. Existing installations of Rust through rustup can be reused.

```sh
sudo dnf install gcc pkgconf-pkg-config fontconfig-devel libxkbcommon-devel wayland-devel libX11-devel
rustc --version
cargo --version
cargo build --locked --release
./target/release/corestat --read-only
```

If Rust is missing, install a current stable toolchain with [rustup](https://rustup.rs/) before the Cargo commands. The Rust version must satisfy the manifest and locked dependencies. Cargo downloads the locked dependencies on the first build. Limit parallel compilation with `CARGO_BUILD_JOBS=2` on memory-constrained machines.

The app has three direct runtime crates. Slint draws the interface, serde_json parses SMART and D-Bus replies, and rustix provides safe Linux operations for filesystem capacity, device permissions, process IDs and the suspend-aware clock. slint-build compiles the UI. Cargo also resolves transitive dependencies. The app has no Python or PySide6 runtime dependency.

## Desktop integration and rollback

A template is included at `packaging/corestat.desktop`. If you want an app launcher, install the binary on your desktop session's PATH and the icon under your user icon theme. Use a separate launcher filename to keep the original panel intact.

```sh
install -Dm755 target/release/corestat "$HOME/.local/bin/corestat"
install -Dm644 assets/corestat.svg "$HOME/.local/share/icons/hicolor/scalable/apps/corestat.svg"
install -Dm644 packaging/corestat.desktop "$HOME/.local/share/applications/corestat-rust.desktop"
```

The tray's Start at login action is optional. It creates a read-only launcher using the current binary location. It declines to replace an existing NitroPanel autostart entry. Disable the Rust entry through the same tray before moving or deleting the binary. To roll back, choose Auto if active, quit the Rust app, and only then restart the old Python panel. Settings are never migrated destructively. Curve import reads the Qt configuration file once when explicitly requested.

## Tests and contributions

```sh
cargo fmt --all -- --check
cargo check --locked --all-targets
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked --all-targets
cargo build --locked --release
```
linux
The tests use fake device writes and a headless Slint renderer. To capture PPM images, create an empty directory and set `CORESTAT_PREVIEW_DIR` to its path when running the tests. See [verification notes](docs/verification.md) for what still needs a physical laptop. All screenshots in this repository use synthetic readings.

## Feedback

[Open an issue](https://github.com/Zayngoodman/CoreStat/issues) with your CoreStat version, laptop model, Linux distribution, kernel version and steps to reproduce the problem. Review logs and screenshots for personal information before posting.
## License

CoreStat is distributed under the
[GNU General Public License v3.0](LICENSE)
(GPL-3.0-only), to the extent that the respective
rights holders are entitled to license the material.

You are free to use, study, modify, and redistribute
this software under the terms of the license.

Third-party libraries, dependencies, and external
components remain subject to their respective licenses.

No exclusive ownership is claimed over AI-generated
material that is not eligible for copyright protection.

## Disclaimer

This software is provided without warranty of any kind.

Hardware compatibility and functionality may vary
depending on the device model, operating system,
kernel version, and installed drivers.

Users should verify hardware compatibility before
enabling hardware controls.

CoreStat is an independent community project and is
not affiliated with or endorsed by Acer Inc.

## Credits

- **Project Creator & Maintainer:** [Zayngoodman](https://github.com/Zayngoodman)
- **AI Code Generation:** Claude and ChatGPT
- **Programming Language:** Rust
- **UI Framework:** [Slint](https://slint.dev/)
- **Hardware Integration:** [Linuwu-Sense](https://github.com/0x7375646F/Linuwu-Sense)

Special thanks to the open-source community for
providing the tools and resources that made this
project possible.
