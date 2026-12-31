# Winova Pulse

A passive native Rust overlay for Windows 11 (development preview v0.4.0).
The empty central capsule is always black, centred on the primary screen with
a fixed 4-DIP top gap. No taskbar entry, tray icon, focus, interaction, console,
installation or automatic startup.

## Activity states

| Activity | Visual behaviour |
|---|---|
| Idle | 184 × 24 DIPs, inside the 32-DIP title-bar reference |
| Volume / mute | 276 × 36 DIPs; lower progress track; mute = empty |
| Brightness | Identical temporary lower progress graphic |
| Caps / Num / Scroll Lock | 276 × 44 DIPs; exact on/off message in the lower strip |
| Music | 276 × 24 DIPs; supplied album thumbnail left; decorative animated bars right |
| Camera / microphone | 240 × 24 DIPs; green / orange dots on the right |
| Music and privacy together | 332 × 24 DIPs; both groups visible without overlap |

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

## Passive design

- Core Audio endpoint volume callbacks; no audio capture or volume changes.
- Power setting brightness notifications; initial notification is a silent
  baseline. Windows-reported automatic changes may also trigger the bar;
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
