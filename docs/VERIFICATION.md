# Pulse v0.4.0 development preview

This is a standalone desktop component, not an OS/application replacement.
Development branch only; full verification, independent review and approval
are required before any production release.

## Acceptance and test plan

| Requirement | Evidence to collect |
|---|---|
| Idle geometry and passive style | Existing Windows smoke test (stop music and camera/mic use first), title-bar and DPI checks |
| Volume and brightness | Volume interactive smoke; change brightness manually on a supported internal display, confirm correct bar and same top margin |
| Lock notifications | Toggle Caps, Num, Scroll, verify on/off text, hold key to test repeat suppression, verify normal typing and lock behavior unaffected |
| Media | Play/pause/stop music in a GSMTC-supporting app; check width-only size, thumbnail, fallback art, 8-fps visual animation, correct track change and pause |
| Privacy | Begin/end camera and mic use separately and together using Windows Settings or a trusted application; compare to OS indicators and confirm width-only behaviour |
| Composition | While music and privacy indicators active, change volume, brightness and locks; confirm the centre stays black, activity areas do not overlap |
| Motion | Exercise every activity pair, interrupted resize, exact final bounds, fixed top margin and pure black centre on every frame; verify visual spring and fade on Windows |
| Timing | Repeat volume/brightness changes, then stop; verify 1.8s dismissal and persistent media/privacy width stays intact |
| Display and interaction | 100–200% DPI, primary monitor/resolution changes, click-through and no taskbar/tray/Alt+Tab/console throughout |
| Privacy boundaries | No audio/video capture, no text/key logging, no network, no modification of system settings or device state |
| Recovery | End process; verify subscriptions and overlay disappear, no persistence and relaunch works |
| Performance | Measure cold/warm launch, idle CPU, working set, handles; repeat with music animation, typing, media changes and privacy events; compare baseline |

Previous v0.3.0 Windows CI passed all eight tests, release build and native
smoke checks. New tests exercise size springs and content blends, interruptions,
exact settling and all activity pairs at multiple DPI scales. The targeted
source/dependency check is run locally and by Windows CI.

Pure layout tests cover DPI, centre, top anchoring, black centre, simultaneous
activity composition, exact lock labels, bounding and artwork size. Native
tests still require Windows; the source security baseline and lock manifest
validation are not a substitute for actual build and runtime verification.

## Design and resource decisions

- Resting pill is 184 × 24 DIPs, top gap 4 DIPs; title-bar reference height 32.
  Persistent activity widens only; transient lock height is 44 DIPs to fit
  text below the original area, while volume/brightness height is 36 DIPs.
- No interaction. Pointer pass-through and nonactivation flags retained.
- Native Core Audio, power events, raw keyboard input and registry change
  notification handles wake the GUI thread. WinRT media events signal a
  bounded channel worker; artwork processing is off the UI thread.
- The animation is stylized and does not inspect the sound. 125ms deadline
  only while media is active; 16ms frames are limited to short spring and content
  transitions. All idle waits are indefinite.
- Windows projection v0.101.0, already used by Winova Calculator, is the only
  direct dependency. Registry lockfile entries use existing workspace checksums;
  validate the resulting lock with Cargo and complete advisory/license scans
  during CI. The initial source scan is limited.

## Known limitations / security considerations

- Brightness power notification is hardware/driver dependent, and does not
  distinguish manual from automatic adjustments. An unreported first value
  is treated as baseline. No DDC/CI polling.
- Raw input sees the keyboard stream but discards every non-lock key
  immediately. It neither consumes keys nor records key input. Background
  toggle state tracking is best-effort and may be affected by remapping,
  injected input or device removal while a key is held.
- GSMTC coverage depends on the playback application. Unknown playback types
  are included; explicit video/image types are excluded. Missing or oversized
  thumbnails are never fetched from an external source by Pulse; the neutral
  fallback icon is shown. Slow media providers can delay worker updates;
  UI remains responsive. No audio capture, no stream content sampled.
- Camera/mic markers in current-user ConsentStore are undocumented Windows
  implementation details, may omit use, and may be stale after crashes.
  Dots are supplementary, not a reliable security guarantee or replacement
  for the Windows privacy indicator. Pulse never starts sensors itself, nor
  changes registry values, privacy settings or permissions.
- Resize animation is time based, with bounded overshoot (~4% of the delta)
  on non-resting targets and a non-overshooting return to the resting size.
  Size settles within 320ms; content crossfades over 120ms. Rapid visual
  interruptions retain up to three weighted outgoing states; old weights are
  discarded once settled. Native monitor topology/DPI changes re-anchor to the
  new screen immediately to preserve centering and the top gap.
- No periodic device, media, brightness, or registry queries. The raw keyboard
  subscription does wake for other keyboard input, which is immediately discarded.
- Win32 FFI, COM callback lifetime and WinRT bindings require actual Windows
  runtime validation. No Rust toolchain or Windows desktop was available in
  the authoring environment. Do not label this a verified production build.
