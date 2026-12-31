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
| Display and interaction | 100–200% DPI, primary monitor/resolution changes, full non-click-through client hit testing, standard arrow cursor (no wait/busy cursor), focus preservation and no taskbar/tray/Alt+Tab/console throughout |
| Presentation modes | `HKCU\Software\Winova\Pulse\Mode` (`0` island / `1` notch, missing or invalid defaults to island); confirm same size/style, notch top snap with square top and concave outward bottom flares, live registry switching, top-clamped elastic drag, arrow cursor, hit testing and no focus theft |
| Volume / brightness controls | Click/drag the lower bar to set volume (Core Audio) or brightness (WMI); click the speaker icon to toggle mute; verify no focus theft and restoration of original OS values |
| Music interaction | Hover while music plays to reveal padded, rounded previous / play-pause / next buttons with a standardised icon grid; click the transport buttons to control the selected GSMTC session; click the upper capsule to launch the music app from its validated AUMID |
| Elastic click / drag feedback | Click or drag in all eight directions (cardinals and diagonals); confirm slight growth, subtle cursor follow and spring-back to exact bounds on release |
| Hide / restore gestures | Drag from an edge toward the centre to hide displayed content; drag from the centre outward to restore it when content is available; confirm no focus theft |
| Privacy boundaries | No audio/video capture, no text/key logging, no network, no automatic startup or shell integration; volume/brightness/music transport changes occur only through explicit pointer input |
| Recovery | End process; verify subscriptions and overlay disappear, no persistence and relaunch works |
| Performance | Measure cold/warm launch, idle CPU, working set, handles; repeat with music animation, typing, media changes and privacy events; compare baseline |

### Current v0.4.0 evidence (development preview)

Executed on the local Windows desktop at 200% DPI (`dpi=192`, 3000×2000
primary screen) against the final release binary:

- `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`,
  `cargo test --locked` (17 library + 2 binary unit tests),
  `cargo build --release --locked` and `python tests/source-security.py`: all passed.
- `powershell -NoProfile -File tests/windows-smoke.ps1`: passed interactive
  styles (`0x08080088`, no `WS_EX_TRANSPARENT`), full `HTCLIENT` hit testing at
  both centre and rounded-corner bounds, standard arrow cursor on hover (not
  `IDC_WAIT`), focus preservation, primary-screen layout, single instance,
  native animated opening/closing, fixed top anchor, exact settled bounds,
  8-direction elastic drag follow/growth/bounce-back, and edge-to-center hide
  plus slightly off-centre outward restore gestures. The same script also
  verifies the registry-selected notch mode: live switch to `Mode = 1`, top
  snap (`y = 0`) with unchanged resting dimensions, arrow cursor, full
  `HTCLIENT` corner hit testing, elastic growth without detaching from the
  top edge, and fallback to island for invalid (`7`) or missing `Mode`; the
  original registry value is restored afterwards.
- Interactive pointer harness: volume bar click produced 74% (target ~75%),
  speaker icon click toggled mute to `True`, brightness bar click produced 59%
  (target ~60%) via WMI; foreground window unchanged. Original OS values were
  restored afterwards.
- Hover/gesture harness with real cursor movement (`SetCursorPos`): hover on a
  playing GSMTC session expanded the capsule to 88 physical px (44 DIP) and
  showed the three rounded buttons at y=68, x=204/240/276. Previous, next and
  play/pause commands reached `Ok(true)`; play/pause toggled the session and
  collapsed the capsule when paused. All eight drag directions showed
  `follow=True grow=True bounceBack=True`; hide and restore both succeeded;
  foreground window unchanged. A real-mouse check with music playing confirmed
  that a hide drag ending ~18 physical px off-centre is restored by a subsequent
  outward drag from that same spot, that hidden content stays at idle bounds
  while hovered, and that `GetCursorInfo` reports `IDC_ARROW` (not `IDC_WAIT`)
  on hover, press, drag and release. Media playback state was restored
  afterwards.
- Registry-mode harness at 200% DPI: `Mode = 1` produced a notch at
  `1260,0,1740,48` (480×48) versus the island `1260,8,1740,56`; hover with a
  playing GSMTC session expanded both to 480×88; `GetCursorInfo` reported
  `IDC_ARROW`; corner `WM_NCHITTEST` remained `HTCLIENT`; a downward drag
  grew to 488×96 with `Top = 0`; live switches `1 → 0 → 1` and missing `Mode`
  moved between `y = 0` and `y = 8` without restart. Registry state was
  restored afterwards.

The versioned smoke script includes the style, hit-test, 8-direction drag,
hide/restore checks. The interactive volume/brightness and hover/media harnesses
ran from outside the repository against the same binary. Remaining acceptance
items above (full DPI/theme matrix, manual lock/privacy workflows, performance
budgets, independent security review) are still outstanding; this is not a
verified production build.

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
  Persistent activity widens only; transient lock and hover-control height is
  44 DIPs to fit content below the original area, while volume/brightness height
  is 36 DIPs. Minimal expansion bounds the elastic transition and press growth.
- No click-through. The whole layered window returns `HTCLIENT`; alpha keeps the
  visible silhouette rounded (island) or square-topped with concave outward
  bottom fillets (notch, 4×4 supersampled coverage). Both shapes share the same
  bounding dimensions and black body. The window class and `WM_SETCURSOR` use
  the standard arrow cursor, avoiding the system wait/busy cursor.
  `WS_EX_NOACTIVATE` and `MA_NOACTIVATE` preserve the previously active
  foreground window.
- Presentation mode is read from `HKCU\Software\Winova\Pulse\Mode` (DWORD `0`
  island, `1` notch; missing/invalid defaults to `0`) with a read-only
  `RegNotifyChangeKeyValue` watch on the `Winova` parent key. No registry
  values are written.
- Native Core Audio, power events, raw keyboard input and registry change
  notification handles wake the GUI thread. WinRT media events signal a
  bounded channel worker; artwork processing is off the UI thread. Media
  transport commands travel over an internal channel to the GSMTC worker; app
  launches run on a short-lived background thread so drag feedback stays
  responsive.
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
- Music-app launch passes a strict allowlist-style check: only a packaged AUMID
  or an absolute `.exe` path reported by the selected GSMTC session, rejected
  when the path is a directory or reparse point (`GetFileAttributesW`) before
  `ShellExecuteW` with no owner window. No arbitrary command or URL is executed.
- All direct file/network capabilities are excluded from `src` (verified by
  `tests/source-security.py`); no settings, registry values or permissions are
  written. The program installs nothing and does not enable automatic startup
  or shell replacement.
- Win32 FFI, COM callback lifetime and WinRT bindings have received local
  Windows runtime validation as recorded above, but full matrix testing and
  independent maintainer review remain outstanding. Do not label this a
  verified production build.
