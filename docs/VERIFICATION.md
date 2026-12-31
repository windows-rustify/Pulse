# Pulse v0.2: scope, security and verification

Status: development preview. No Windows application or system component is
replaced. No binary is included; release gates are pending.

| ID | Acceptance criterion | Intended verification | Current status |
| --- | --- | --- | --- |
| P-01 | Pure black empty resting pill | Pixel tests, visual check | Implemented; Windows unverified |
| P-02 | Resting pill centred in the standard 32-DIP title-bar space | Layout tests at 100–200% DPI, native bounds check | Implemented; Windows unverified |
| P-03 | No taskbar, Alt+Tab, tray, or console | Window style smoke and manual shell checks | Implemented; Windows unverified |
| P-04 | Click-through and non-activating throughout | Native style/focus smoke and manual pointer check | Implemented; Windows unverified |
| P-05 | Real system master-volume changes expand pill | Core Audio callback, manual/interactive smoke | Implemented; Windows unverified |
| P-06 | Expanded width and height are each 150%; fixed top gap and centred | Geometry tests; interactive smoke | Implemented; Windows unverified |
| P-07 | Bar appears only below the original black zone and reflects volume/mute | Pixel tests at multiple DPIs, manual screenshot | Implemented; Windows unverified |
| P-08 | Collapse 1.8 seconds after last change; no idle polling | Event-loop review, rapid changes/manual smoke | Implemented; Windows unverified |
| P-09 | New default playback endpoint reconnects; no audio device still leaves pill | COM lifetime tests, actual hotplug test | Implemented; Windows unverified |
| P-10 | Single instance and safe exit without system modifications | Native smoke, recovery check | Implemented; Windows unverified |

## Original visual baseline

- Resting: 184 × 24 DIPs, centred within a 32-DIP reference title bar (4-DIP gap).
- Volume: 276 × 36 DIPs, unchanged 4-DIP gap, horizontal centre unchanged.
- Pure black (#000000) upper region; 4 × 4 coverage-sampled round edges.
- A rounded dark gray progress track approximately half the expanded width sits
  wholly inside the added 12-DIP lower band. Light gray fill indicates actual
  master level; mute is empty. No text, icons, gradients, other app assets.
- At 125% or other fractional scales, a half-pixel centre is rounded down,
  keeping the overlay centred to the nearest available physical pixel.
- Transient expansion/collapse is immediate for this preview, not animated.
  1.8-second inactivity hold selected as a product default.

## Security and recovery

- The overlay is user-level, non-activating, click-through and remains visible
  in Task Manager. No shell modifications, persistence, hooks, file access,
  network, elevation, audio recording, or changes to system/volume settings.
- The only new OS capability is a read-only subscription to the default render
  endpoint via Core Audio. Callbacks post small integer signals, not borrowed
  pointers or mutable UI state. GUI-thread queries read actual level/mute state.
  COM registrations are explicitly unregistered before owned interface release;
  stale endpoint generations are ignored. No callbacks wait on the GUI thread.
- Raw COM and GDI ABI definitions require Windows compilation and independent
  review against Windows SDK headers, including x64/ARM64 if claimed.
- The message loop blocks indefinitely at rest, and uses a deadline-limited wait
  only when a volume display is active. There is no polling or Windows volume
  flyout suppression. The program never changes the user's actual volume.
- No third-party dependencies. The source-security script is an initial targeted
  source/secret scan, not a comprehensive security review.
- Local session mutex prevents repeat launches; a same-session process might
  cause a denial of launch by precreating the named mutex (availability only).
- Shutdown: end Pulse in Task Manager; no installation or system configuration
  to restore. No privileged operation is performed.

## Interactive Windows checks

1. Launch on Windows 11 while a normal application is focused. A black pill
   should appear at top centre, sit inside the standard title-bar reference,
   and not steal focus or show a console.
2. Verify taskbar, Alt+Tab, tray (including hidden icons), click-through and
   touch/pen behaviour both when resting and during a volume display.
3. Change volume using the media keys, Windows Quick Settings slider, and
   Settings. Confirm the bar changes to the true level with no change to volume
   due to Pulse. Windows' own volume UI may also appear.
4. Check 0%, low, middle, high and 100%; mute/unmute at a nonzero level; verify
   only the expanded lower region receives nonblack pixels. Continue changing
   volume rapidly; verify no premature collapse and approximately 1.8-second
   inactivity timeout. No change should be shown at initial launch.
5. Run tests/windows-smoke.ps1 -VolumeInteractive for expansion and collapse
   geometry assertions. Check the primary monitor's top gap and center remain
   constant in both states at 100%, 125%, 150%, 200% DPI, on different desktops
   and in light/dark/high-contrast themes. Save approved visual evidence.
6. Change primary monitor and resolution, including while expanded. Switch
   default playback output, unplug/reconnect headphones, and test a no-audio
   device session. Verify callbacks resume after switching and no stale bar
   appears. Verify restart if Core Audio itself initially failed to initialize.
7. Launch a second copy and end pulse.exe through Task Manager. Make sure the
   pill disappears, relaunch works, and no background service is left.
8. Measure launch, CPU, working set, GDI handle count and binary size across
   repeated volume changes and idle; establish project budgets and regressions.

## Evidence and limitations

- Development source, locked zero-dependency manifest, independent layout and
  raster unit tests, callback reference-count test, and native Windows smoke /
  optional interactive test are supplied.
- The targeted source/dependency baseline passed locally, along with an
  independent geometry calculation across 24 DPI/monitor combinations. Rust compiler,
  Windows desktop and PowerShell were unavailable in the authoring environment.
  Build, lint, Rust unit tests, live Core Audio callbacks, actual click-through,
  Windows geometry, visual comparisons, and performance remain unverified.
- Actual title bars may differ by application. This uses the standard 32-DIP
  design reference, not process-specific window tracking or work-area changes.
- Installer/recovery integration is not applicable to this standalone preview.
  Maintainer review and mandatory verification on Windows remain required
  before release or merge.
