# Winova Pulse

A lightweight native Rust overlay for Windows 11 (development preview v0.4.0).
The empty central capsule is always black and centred on the primary screen.
No taskbar entry, tray icon, focus theft, console, installation or automatic
startup. The capsule accepts pointer input for its own controls but never
activates or takes keyboard focus.

## Presentation modes

The presentation is selected by a read-only registry DWORD:

`HKCU\Software\Winova\Pulse` → `Mode` (`0` = island, `1` = notch; missing or
invalid values default to `0`). Pulse never writes registry values.

- **Island (`Mode = 0`, default):** the original floating rounded capsule with
  a fixed 4-DIP top gap.
- **Notch (`Mode = 1`):** the same dimensions, black body, content and controls,
  snapped flush to the top of the primary screen (`0` gap), with squared-off
  top corners and concave quarter-circle fillets flaring outward at the bottom.
  Elastic drags still follow horizontally and grow, but never detach the notch
  from the top edge.

Changes to `Mode` are observed live via a read-only registry notification; no
restart is needed. If the Winova key does not exist when Pulse starts, create
it (or set `Mode`) and restart Pulse to pick it up.

## Activity states

| Activity | Visual behaviour |
|---|---|
| Idle | 184 × 24 DIPs, inside the 32-DIP title-bar reference |
| Volume / mute | 240 × 36 DIPs; lower rounded progress track with speaker/mute icon; click or drag the track to set volume, click the icon to mute |
| Brightness | 240 × 36 DIPs; rounded sun/brightness progress track; click or drag to set brightness via WMI, with Display settings fallback |
| Caps / Num / Scroll Lock | 240 × 44 DIPs; exact on/off message in the lower strip |
| Music | 240 × 24 DIPs; rounded supplied album thumbnail left; decorative animated bars right; hover reveals small rounded previous / play-pause / next controls; click elsewhere launches the music app |
| Camera / microphone | 232 × 24 DIPs; rounded green / orange dots on the right; click opens Windows privacy settings |
| Music and privacy together | 240 × 24 DIPs; both groups visible without overlap |

Every activity resize uses a time-based, lightly elastic spring (up to 320 ms),
with a 16 ms frame deadline only while transitioning. Width and height move
independently, and a new event retargets from the current position and velocity.
The resting bounds never shrink; content crossfades over 120 ms. The monitor
geometry is cached during frames and only refreshed on display/settings events.

The latest transient notification replaces the previous one and closes after
1.8 seconds without a change. Persistent activities remain until their event
source signals that they have ended. The persistent width and transient height
can combine; the original upper central area is always black. Width-only
activity does not affect the top margin or resting height. Sizes are in logical
pixels and rounded to physical pixels for DPI.

## Interaction

- No `WS_EX_TRANSPARENT` and no `HTTRANSPARENT`: the whole layered window
  hit-tests as client, so no part of the capsule is click-through. The visible
  silhouette stays rounded through per-pixel alpha. `WM_SETCURSOR` and the
  class cursor show the standard arrow (never the system wait/busy cursor).
  `WS_EX_NOACTIVATE` and `WM_MOUSEACTIVATE => MA_NOACTIVATE` keep focus with
  the previously active application.
- Tapping or dragging the bar shows a volume or brightness slider with a
  speaker/mute or sun icon indicating which value the progress bar displays.
  Slider clicks/drags call documented Core Audio (`SetMasterVolumeLevelScalar`,
  `SetMute`) and WMI (`WmiMonitorBrightnessMethods::WmiSetBrightness`) APIs,
  with a `ms-settings:display` fallback when brightness control is unsupported.
- While music is playing, hovering over the bar reveals three small rounded
  previous / play-pause / next buttons with standardised icons and padded
  corners; clicking the rest of the bar launches the music app. Transport
  controls use GSMTC `TryTogglePlayPauseAsync`, `TrySkipPreviousAsync` and
  `TrySkipNextAsync` on the selected session. Launching uses a strictly
  validated packaged AUMID or absolute `.exe` path (with directory and
  reparse-point checks before `ShellExecuteW` on a background thread).
- Clicking or dragging in any of eight directions gives subtle elastic
  feedback: the capsule grows slightly, follows the pointer, and springs back
  on release (in notch mode, vertical follow is clamped so the top stays
  snapped). Dragging from an edge toward the centre hides displayed content
  (while keeping idle bounds); dragging outward from a forgiving central zone
  restores it when available.

## Passive design

- Core Audio endpoint volume callbacks; no audio capture. Volume and mute change
  only when the user clicks or drags the volume bar or speaker icon.
- Power setting brightness notifications; initial notification is a silent
  baseline. Brightness changes only when the user clicks or drags the brightness
  bar. Windows-reported automatic changes may also trigger the bar;
  the notification does not identify the origin of a change. External monitors
  that do not publish this event (e.g. DDC/CI) are not covered.
- Raw Input keyboard notifications with INPUTSINK, never NOLEGACY or a global
  hook. Only Caps/Num/Scroll transitions are processed; all other keys are
  discarded immediately without translation or storage. The background key
  state is a best-effort baseline; synthetic/remapped events may desynchronise.
- Global System Media Transport Controls (GSMTC) callbacks for session,
  playback and media-property changes. Art is decoded on a sleeping,
  event-driven worker only from the current selected media session, bounded
  to 8 MiB compressed input, 4096 source pixels per dimension and 32×32 output.
  Explicit video/image playback is excluded; players not reporting a media type
  are treated as music. Missing artwork uses a neutral icon. Apps not exposing
  GSMTC cannot be detected by Pulse. The animation is a decorative 8-fps
  sequence, not a recording or analysis of audio.
- Presentation mode: current-user `HKCU\Software\Winova\Pulse\Mode` DWORD,
  read-only registry notification; no writes.
- Camera and microphone usage: current-user CapabilityAccessManager
  ConsentStore registry notifications, read-only. Registry change wakes the
  program; no polling, no opening/recording camera or microphone. This is
  a best-effort Windows implementation detail, not a guaranteed security
  indicator; Windows' own indicators remain authoritative.
- Idle waits indefinitely for messages or registry notifications. The only
  scheduled work is an inactivity timeout, short resize/content transitions at
  roughly 60 fps, and the 8-fps media animation while music is active. No system status is periodically queried by that animation.

## Build

Windows 11, Rust stable (1.85+) and Visual Studio C++ build tools / Windows SDK:

```powershell
cargo build --release --locked
.\target\release\pulse.exe
```

The official Microsoft Windows Rust projection is pinned to 0.101.0 (matching
Winova Calculator). No UI framework, network client, audio device capture, or
image decoder dependency beyond the Windows-provided APIs. The application does
not suppress native Windows volume/brightness or privacy displays.

Stop Pulse using Task Manager (pulse.exe) or `Stop-Process -Name pulse`.
Nothing is installed or persisted.

## Verification

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo build --release --locked
powershell -NoProfile -File tests/windows-smoke.ps1
```

Run the geometry/interaction checks on an ordinary Windows desktop (with no
music or sensor use for the original idle smoke test). See
[verification](docs/VERIFICATION.md) and [project guidelines](PROJECT_GUIDELINES.md).
