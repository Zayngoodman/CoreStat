# Verification record

The port is based on the supplied 1,049-line Python application. The original file and its desktop setup were kept outside this repository. The wordmark, Peak 04 symbol and original navigation icons were extracted from its embedded SVGs.

## Automated checks

The build environment was Linux x86-64 with Rust 1.101.0 and Slint 1.19.1. The release executable was compiled and the read-only diagnostic ran on a generic Linux host. Rustfmt, Cargo check and Clippy with warnings denied passed. All 28 automated tests passed in version 0.1.5.

| Area | Coverage |
| --- | --- |
| Controller lock | Live Python record, abandoned Qt record, native contention, malformed or foreign identity, symbolic and hard links, replacement on exit |
| Fan controller | Curve interpolation and rounding, hysteresis, 90 °C reset, stale readings, suspended GPU, rejected writes, rejected profile changes and blocked read-only actions |
| Guard | Simulated pipe loss, invalid values, suspend gap, stale commands, timeout boundary and mismatched readback |
| Sensors | CPU counter reset and missing topology, partial GPU fields, multiple suspended adapters |
| Power and drive data | Matching battery units, missing design capacity, NVMe wear above 100%, UDisks2 field units, physical drive selection |
| Lighting | Static and firmware command formatting, invalid colors |
| Interface | All nine Slint views plus the second GPU rendered offscreen at 800 × 768 logical pixels with 100%, 125% and 150% display scaling using sample data |

The reference laptop was not available. No hardware commands were applied. This is a development build. The integration tests below remain open.

## Manual checks on Fedora KDE

- [ ] Check window controls, the title bar double-click and KWin maximize shortcuts. The compact window should stay at the same logical size.
- [ ] Confirm the greeting matches the current session. Scroll Hardware, check the battery labels and verify that About opens both profiles in the configured browser.
- [ ] Start with read-only monitoring. Compare readings over the same interval with KDE System Monitor. Confirm device identity and a sleeping discrete GPU.
- [ ] Check actual NVMe or SATA reporting, battery design capacity and charge. Confirm missing metrics remain unavailable.
- [ ] Test Wayland and X11 windowing, tray activation, closing and reopening, second-instance activation and opt-in startup. Confirm the old launcher is untouched.
- [ ] Quit any existing controller. Check supported sysfs controls and permissions before enabling device writes. Confirm Auto readback and both tachometers first.
- [ ] Verify normal shutdown returns active fans to Auto. Use the included test doubles for failures and temperature thresholds. Avoid deliberate overheating or interrupting a live cooling controller.
- [ ] Validate lighting presets, effects, brightness, charging limiter and profiles on supported hardware. Restore original settings afterward.
- [ ] Check suspend/resume from read-only mode first. If controls pause, verify Auto before restarting.
- [ ] Review source, branding and third-party terms before a public distribution.

## Implementation map

| Files | Responsibility |
| --- | --- |
| src/host.rs, src/monitor.rs, src/storage.rs | Bounded utility calls, Linux metrics, battery and drive data |
| src/control.rs, src/ownership.rs, src/guard.rs, src/worker.rs | Controller state machine, independent watchdog and background tasks |
| src/main.rs, src/desktop.rs | Command-line options, window, tray, session lock and autostart |
| src/dashboard.rs, ui/, assets/ | Display data, sample fixtures, Slint views and SVGs |
| src/preview.rs | Offscreen rendering smoke test |

The reference design's graphics-card label is dynamic in live mode. Fixed model names and illustrative capacity values occur only in the labeled demo. Per-zone colors support the HSV field, twelve swatches and six-digit HEX values. Qt-specific dialogs have been replaced. Start at login is opt-in and always starts read-only. No automatic migration of personal configuration is performed.

### Version 0.1.5

About shows a single centered GitHub card. A pointer test verifies that clicks to either side of the card do nothing and that clicking the card dispatches exactly one GitHub URL to the mock platform. The release updater accepts original builds from 0.1.1 through 0.1.4.

### Version 0.1.4

The offscreen test requests maximization and verifies that the window returns to its compact state. It checks that the Hardware header and shortcuts are unchanged after a scroll, that opening a monitor resets the scroll offset, and that the 56-pixel battery track and limit button align at each scale. It covers battery selection, an unknown model and an absent battery. Unit tests exercise the account and hostname fallbacks. These tests run without KWin or a real browser.

The updater was tested with each original 0.1.1, 0.1.2 and 0.1.3 executable in a temporary home. Checks include a busy app, a damaged release, a repeated update, rollback, reinstallation and preservation of the launcher and autostart entries.

### Version 0.1.3

The home view uses a dedicated gamepad for Gaming and an exit arrow for Quit CoreStat. The collapsed sidebar has a tooltip for Quit. In both compact and wide layouts, simulated clicks on the two icons sent the appropriate separate commands to a fake receiver. The same test checked that Gaming remained disabled in read-only mode. The dashboard was visually inspected using offscreen renders. A local test exercised upgrade and rollback for both 0.1.1 and 0.1.2 with the packaged binaries. No fan or power control behavior changed.

### Version 0.1.2

The split-screen test checks all four gauge areas. Pointer events verify that a single-zone swatch keeps the other zones unchanged, All zones updates the full preview, and the hue and saturation/value fields produce the expected RGB values. A mock receiver checks the read-only and invalid-input guards. Other cases cover missing clock readings, inventory grouping, multiple adapters and scoped engine values.

The updater was exercised in a temporary user home with spaces in its name using the actual 0.1.1 and 0.1.2 binaries. It rejected a busy lock and a modified update, preserved desktop and autostart files, verified the backup and successfully rolled back and reinstalled. The supervised test environment does not provide a graphical desktop session. Check the KDE icon, tray behavior and physical keyboard on a real system after upgrading.

### Version 0.1.1

In a separate Linux test environment, a Qt 6.8 QLockFile created by a Python process was recognized as busy. After a simulated abrupt exit the remaining Qt file was identified as stale. The diagnostic did not modify either file. The tests use temporary files and do not apply any Acer commands. Opening the old tray window via the local desktop socket and controller ownership on the target Fedora session still need a real desktop check.
