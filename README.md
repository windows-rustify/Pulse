# Winova Pulse

A small, standalone Rust desktop overlay for Windows. Development preview
**v0.2.0** presents a black resting capsule and a transient system master-volume
progress bar. It is an original optional desktop component, not a replacement
for a Windows application.

## Behaviour

- Resting capsule: 184 × 24 device-independent pixels, centred horizontally
  within the primary monitor's top 32-DIP Windows 11 title-bar reference area
  (4 DIPs from the top of the screen).
- On a change to the default playback device's master volume or mute state:
  expand to 276 × 36 DIPs (+50% width and height), keeping the same screen
  centre and exact same top margin. The volume progress bar is confined to
  the additional lower strip; the original top zone remains entirely black.
- The current level is represented by a light fill against a dark gray rounded
  track. Muting displays an empty track. After 1.8 seconds without another
  level/mute change, return to the original black pill. No text or icons.
- Click-through, non-activating, no taskbar button, Alt+Tab entry, tray icon,
  console, title bar, menu, global hooks, network access or automatic startup.
- One instance per Windows session. DPI and display changes recalculate all
  coordinates; other windows cannot move the pill.
- Core Audio callback subscription: read-only system volume, no interception of
  keyboard shortcuts, no audio capture, no changes to the user's volume. Default
  playback output changes cause the monitor to rebind without showing a stale
  level. If audio is unavailable, remain black. If COM initialization itself
  fails, restarting Pulse is necessary to retry audio initialization.
- Event-driven GUI thread and a single inactivity deadline; no periodic polling
  or idle repaint loop. No third-party Rust dependencies.

Pulse uses the common 32-DIP title-bar reference, not individual applications'
variable caption heights. Other topmost windows, exclusive fullscreen apps and
secure desktops may cover it. Pulse does not suppress Windows' own volume flyout,
and does not reserve work area or modify window chrome. One overlay on the
primary monitor is intentional. At fractional DPI, rounding may differ by one
physical pixel. This preview switches between sizes immediately (no tweening).

## Build and run

Use Windows 11 or Windows 10 version 1703 or later, Rust stable (1.85+), and
the Visual Studio C++ build tools / Windows SDK. Windows 11 x64 is the first
intended validation platform; runtime compatibility is not yet verified.

```powershell
cargo build --release --locked
.\target\release\pulse.exe
```

Change the master volume using Windows Settings, Quick Settings or hardware
volume keys. Pulse is deliberately noninteractive. To stop it, end **pulse.exe**
in Task Manager or run:

```powershell
Stop-Process -Name pulse
```

No system changes are made or persisted. After stopping Pulse, delete the
executable to remove it; no restart or elevation is needed.

## Development

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
powershell -NoProfile -File tests/windows-smoke.ps1
```

For an optional hands-on volume geometry check in an interactive Windows session:

```powershell
powershell -NoProfile -File tests/windows-smoke.ps1 -VolumeInteractive
```

The test does not change the system volume itself. It asks the tester to change
it, checks expansion and collapse bounds, and leaves the tester's selected
volume unchanged.

See [scope and verification](docs/VERIFICATION.md) for outstanding Windows
checks and security considerations. [Project guidelines](PROJECT_GUIDELINES.md)
apply. Do not merge or publish as verified until the applicable gates pass.
