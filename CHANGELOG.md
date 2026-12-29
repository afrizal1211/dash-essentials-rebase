# Changelog

All notable changes are documented here.

The sections below `## 1.18.5` are the upstream Rodin Essential release
history, kept verbatim as the record of the project this tree is a port of.
The port's own changes are at the top.

## 1.23.22

### Added
- Conditional profiles can follow the battery level and the time of day, not
  only charging and screen state: a battery window (min/max percent) and a
  time window (start/end hour, wrapping midnight) are edited in the profile
  editor and ranked below charging and screen conditions.
- A read-only subsystem self-test (`ACTION diag.selftest`) checks every
  subsystem the daemon drives and is shown in Diagnostics with one row per
  subsystem and a summary.
- The settings backup can run automatically on a weekly, biweekly or monthly
  schedule. The daemon writes the bundle into its own state folder and keeps
  the newest five; the schedule is edited next to the dexopt schedule.
- Per-app profiles can set the panel brightness (1-255) while an app is in
  front, restored when it leaves.
- Per-app profiles can also set the kernel swappiness (0-200). It only writes
  vm.swappiness, so the swap device keeps its contents, and the global guard
  leaves the value alone while a profile owns it.

### Fixed
- Rows with a long label next to a value no longer overflow at large text
  sizes on the Charging, Mali GPU and Settings screens.
- A ListTile inside a SurfaceCard no longer trips the invisible-ink assertion;
  the card now provides the Material its children paint on.
- A global command can no longer take back a control a foreground app's profile
  owns: the backlight and both GPU window writers (level and range) are now
  gated like touch, CPU and swappiness already were. Sunlight and the Game
  Space session restore also leave the backlight alone while a profile owns it,
  and the late-boot restore no longer resets ZRAM size or compression under an
  owning profile.

## 1.23.21 — Betelgeuse
### Fixed
- The one-line FPS overlay shows GPU utilization again. The light snapshot
  used by the overlay now includes the GPU sensor the chip renders.
### Added
- Bounded screenshot and screen-recording commands for the separate Game Space
  app through the protected bridge.

## 1.23.20 — Altair
### Changed
- Dash Essential and Dash Game Space now share a newly generated release
  signing key. Install both builds from this release set; older installs must
  be uninstalled before updating because their signing identity changed.

## 1.23.19 — Deneb
### Added
- A signature-protected bridge lets the separate Dash Game Space app apply
  per-game profiles, overlay controls and hardware settings through Dash
  Essential. Both apps must be signed with the same release key.
- Bounded privileged commands for Wi-Fi, Bluetooth, brightness, volume and
  per-session touch injection from Game Space. Overrides are restored when
  the session ends or its lease expires.

## 1.23.18 — Canopus
### Changed
- The FPS overlay requests a light snapshot: only the frame reading and the
  four values the chip prints, instead of the full recorder sample on every
  poll. The hidden overlay also slows its poll rate.
- The overlay app picker has a Clear action for removing every selection at
  once.

## 1.23.17
### Added
- FPS overlay: the chip now shows FPS, CPU, GPU, RAM and battery on one
  compact line. Temperature and package name leave the chip but stay in
  FPS history.
- FPS overlay can follow selected apps. Turn on "Only selected apps" in
  appearance settings, pick the games, and the overlay shows itself only
  while one of them is in front.

## 1.23.16

### Added

- Every control screen now explains itself: a short description sits under
  each card title, and an info button opens a fuller explanation of what
  the setting does, what the app remembers and restores, and when a wrong
  step can only be undone by a reboot.

## 1.23.15 — Sirius

### Added

- MediaTek GPU and memory controls for Dimensity phones: pin the GPU to a
  fixed frequency, disable the kernel's GPU thermal limiter
  (`thermal/gpt`), flip the game-boost switches (FPSGO, FBT ceiling,
  Perfmgr, GED KPI, DCS), and force the memory (DDR) to a fixed speed
  step. Anything you switch is remembered and restored when you release
  it, so none of this needs a reboot to undo.

### Fixed

- Pinning a fixed GPU frequency failed on the Dimensity 9400 with
  "Operation not permitted". This chip's kernel refuses one helper node
  (`fix_custom_freq_volt`) for every app — Scene fails on it too and
  simply ignores the failure, then pins the frequency through a different
  node. The app now does exactly that: it picks your frequency's row from
  the GPU's OPP table and pins through `fix_target_opp_index`, and only
  reports a problem if that write fails. Leftovers from earlier failed
  attempts are cleaned up automatically on the first try.
- On this phone the voltage-locked pin variant is refused by the kernel
  itself, so the app now says so and asks for the plain frequency pin
  instead of failing with a raw error.

### Note

- A wrong GPU voltage or DDR step can freeze the phone until reboot. The
  lists only offer steps the hardware itself declares, but combine these
  controls carefully.

## 1.23.14 — Vega

### Fixed

- FPS history export now saves instead of reporting "The export could not be
  saved." The CSV and graph PNG were written with `RedFox/FpsRecord/` and
  `RedFox/FPSRecord/` as their MediaStore relative path, which is not a
  writable root on Android 10 and later; the insert returned null and the
  export gave up before writing anything. Both now land in `Download/`.
- The settings backup export had the same path defect and is fixed with it.

### Note

- 1.23.13 could force close on launch: a JNI method had a signature its Java
  declaration did not match, so the native side read a garbage pointer. That
  method is removed and the bridge it duplicated already initializes from
  `ANativeActivity_onCreate`. Do not install 1.23.13; use this build.

## 1.23.13 — Polaris

### Added

- Settings backup import and export, so every restorable setting can be
  carried to another phone. Export writes one JSON bundle of the hardware
  state, per-app profiles, conditional stack, dexopt schedule, appearance,
  and motion settings to Downloads through MediaStore, then offers a share
  action for Drive or any other transport. Import picks the bundle with the
  system file picker, refuses one made for another platform, normalizes the
  custom background to what this phone can still resolve, and replays the
  hardware half through the same daemon code paths a live setting uses
  instead of copying files over them. Import replaces everything, and every
  domain that fails is reported instead of aborting the ones that would
  have applied.

## 1.23.12 — Alcor

### Added

- Per-app GPU frequency control. The Mali GPU card now offers the same
  Frequency Range / Exact Lock choice the CPU clusters have, picking from
  the OPP clocks the working OPP table publishes (`gpuFrequencies` in
  `GET app.capabilities`). The range is written to the devfreq limits and
  the GED boost ladder without touching the global profile, and user
  chosen bounds survive a vendor clamp readback as long as the live clock
  stays inside the requested range. Choosing Frequency Control replaces the
  GPU profile level for that app; clearing it falls back to the level.
- A GPU vendor watchdog. While a per-app profile owns the GPU, the daemon
  re-arms the devfreq and GED bounds every five seconds when the vendor
  thermal service clamps them below the profile target, and stops above
  47 °C so the re-arm never fights a real thermal trip.

### Fixed

- `GET app.capabilities` reports the GPU OPP table the device publishes,
  so the per-app editor only offers clocks the kernel actually has.
## 1.23.11 — Mizar

### Added

- Exact Lock on the per-app CPU frequency control. The cluster card now
  offers the same Dynamic Range / Exact Lock choice the global CPU screen
  has: Exact Lock writes the same supported clock to both
  `scaling_min_freq` and `scaling_max_freq`, so the governor can no longer
  scale the cluster while the app is in front. Dynamic Range keeps the
  minimum and maximum pair. The saved profile keeps the `range` field, so
  nothing changes for existing profiles.

### Fixed

- The Conditional Profiles screen did not compile: a `finally` block that
  closed with `});` instead of `}`, a refresh-rate field that shadowed the
  `_refresh` method, and a bool? assigned to a bool. 1.23.10 carried these
  and its Flutter and module builds failed; this release ships the screen.
## 1.23.10 — Lyra

### Added

- Conditional Profiles, a new Control Hub screen and the fixed layer between
  the per-app profiles and the global one. A conditional answers the state of
  the device instead of an app: while charging, while the screen is off.
- The stack has one precedence rule and it is fixed: a charging condition
  outranks the screen state, and the profile the stack picks only takes over
  when no foreground app holds its own profile. The global profile is what
  the stack falls back to.
- The daemon polls the charger and the screen state, so a conditional flips
  within seconds of the state changing instead of waiting for the next
  foreground event.
- Host bridge whitelists `GET conditional.list`,
  `SET conditional.save <json>`, and `ACTION conditional.delete <name>`.

### Changed

- `GET app.controls` reports the active conditional as the owner while one
  holds the controls, so the owner field stays an honest answer about what
  is holding them.

## 1.23.9 — Spica

### Added

- DexOpt Scheduler, a new Control Hub screen. The daemon recompiles app dex
  code on a weekly, biweekly, or monthly schedule, but only while the screen
  is off and the device is charging, so the work costs nothing the user can
  feel. Packages can be excluded line by line, and the screen shows the last
  run and the last failure. The schedule lives in `dexopt.json` next to the
  other daemon state.

### Changed

- The host bridge now allows `GET dexopt.status` and `SET dexopt.schedule`
  through the per-app controls socket, so the scheduler screen talks to the
  daemon over the same channel the other controls use.
## 1.23.8 — Rigel

### Changed

- Per-App Controls learned two new controls, both detected from the kernel
  nodes and offered only when the nodes exist, so a kernel without them is
  unchanged:

  - Scheduler utilisation clamps (UClamp): a per-app minimum and maximum
    between 0 and 1024 are written to /sys/devices/system/cpu/cpuN/uclamp_min
    and uclamp_max for every published CPU. A clamp is honoured by the
    scheduler directly, so a floor survives the vendor thermal service
    rewriting CPU frequencies. The clamps captured before the profile are
    restored on exit.

  - FPSGO: the MediaTek frame-deadline scheduler can be switched per app
    through /sys/kernel/fpsgo/common/fpsgo_enable, for scenes that miss
    fewer deadlines without kernel frame scheduling. The original state is
    restored when the profile releases.

## 1.23.7 — Sora

### Changed

- Foreground detection now has a third source, adapted from the mechanism
  RedFox Prism's daemon uses: a scan of /proc that reads each process's
  Android user, command line, and out-of-memory adjustment. When the activity
  manager reports a foreground that owns no profile, the process scan decides
  what it means. The game's own processes are still in the foreground (low
  oom_score_adj) means the report is transient, so the profile is kept at
  once, without waiting for the release grace window, and the event is
  recorded in diagnostics as a foreground.proc_confirmed info entry. Only a
  profiled app's processes are matched, and the Android user must match too,
  so a dual app or a work profile clone never confirms the other user.

## 1.23.6 — Hikari

### Fixed

- A transient foreground loss no longer takes the per-app profile away. The
  activity manager reports a null top resumed activity between game scenes,
  while the notification shade is open, or while the diagnostics app itself is
  in the foreground exactly like a real app switch, and every such report
  released the profile back to the global one: the global CPU ceiling and the
  global GPU profile were re-imposed for the second the game's own profile was
  away, and the per-app CPU ceiling looked like it never applied. The release
  now waits for the foreground to have owned no profile for a full grace
  window before it hands the controls back. A resume event still applies
  immediately, so a real switch is instant.

### Changed

- The module codename shown by the Flutter UI now follows the module (Hikari);
  it had been left at the 1.23.3 name.

## 1.23.5 — Sakura

### Changed

- Foreground app detection keeps the Android user a package was last resolved
  to. When the activity manager does not answer and only the accessibility
  tracker has the package, the profile lookup used to assume user 0, so a
  dual app or a work profile app never matched its own per-app profile. The
  last resolved user is now remembered and reused. A disagreement between the
  accessibility tracker and the activity manager is recorded in diagnostics
  as a `foreground.mismatch` warning, which is the fingerprint of a per-app
  profile landing on the wrong app.

### Fixed

- Per-app CPU frequency ranges no longer fail when the vendor thermal
  service clamps the cluster below what was requested, the same way the GPU
  path was fixed in 1.23.4. A read-back that stays inside the requested
  range (the ceiling came down or the floor went up) is accepted as an
  armed-but-capped state with a `cpu_freq.clamped` warning instead of
  refusing the control, which made the per-app CPU ceiling look like it was
  never applied. Read-backs that widen past the request are still hard
  failures.
- A CPU governor that is missing from `scaling_available_governors` on the
  first read is re-read once before the write is refused. The policy list is
  re-published while a thermal mode change or hotplug is in flight, so a
  single short read refused governors that were available a moment later.

## 1.23.4 — Hoshi

### Fixed

- GPU frequency writes no longer fail when the vendor thermal/power service
  clamps the node below what was requested. On MT6991 the per-app profiles
  apply cleanly, but the thermal service (THERMAL_AP) keeps the Mali devfreq
  node below the requested value while the device is warm, for example
  598 MHz requested with 520 MHz kept. The strict read-back check treated
  that as a write failure, so every re-apply and restore failed and the whole
  per-app profile (CPU governors, cores, touch) was rolled back repeatedly,
  ending with the global profile re-applied mid-game. A read-back that stays
  inside the GPU operating range is now accepted as a vendor clamp: the write
  returns success, the clamped value is persisted as the live one, and a
  `devfreq.clamped` warning is recorded in diagnostics. Read-backs outside
  the operating range are still hard failures. The same tolerance is applied
  to the GPU min/max sysfs writes and to the uncap reset check.

## 1.23.3 — Tsuki

### Fixed

- Per-App Controls no longer hold a control hostage when the platform takes it
  back. If a vendor service re-clamps a setting after the profile applied it,
  the re-apply fails and the control is returned to the global settings right
  away. Before, the control stayed owned by a profile that did not have it, so
  the global setting for it was refused with "owned by the foreground app's
  Per-App Controls profile" while the app was not getting it either. The
  refusal is still reported per control, and the rest of the profile is still
  applied.

## 1.23.2

### Changed

- The status notification now uses its own layout instead of mirroring the
  decompiled RedFox Prism battery notification: the collapsed title carries
  the headline number (live power in W while discharging, drain %/h otherwise,
  "Dash Essential" when neither is available), and the compact text reports
  charging/using state plus on/off/deep-sleep durations. The expanded body
  stays unchanged. Drain rate is suppressed while charging unless the level
  reads 100%.
- Thermal safety in adaptive CPU profiles no longer falls back to full clock
  when a reading sits at or above the safety ceiling; such readings are
  clamped to the ceiling so the profile lands at its floor instead of
  pinning the CPU at max.
- The FPS overlay's refresh-rate budget now reads the panel peak refresh
  rate from the backend snapshot instead of assuming 60 Hz.

### Fixed

- A devicetree reporting `max_safe_temp_c` equal to or below
  `min_operating_temp_c` produced a NaN headroom that clamped the CPU
  target to 1 kHz; the degenerate band is now treated as "no headroom".
- CPU topology probing in the FPS telemetry path read cores 0..7 from a
  hardcoded count; it now parses /sys/devices/system/cpu/present.
- The FPS overlay JNI bridge mapped every call failure to the
  permission-missing code; real errors now return -1 so the caller can
  report them instead of silently disabling the overlay.

## 1.23.1

### Changed

- Release codename updated to **Phoebe**.

### Fixed

- The accessibility foreground detector compared the incoming package name
  against itself instead of the app's own package, so per-app profile
  switching never saw foreground changes.
- `dash_host_export_save` trusted FFI-provided buffer lengths; oversized or
  negative lengths are now rejected instead of read out of bounds.
- The predictive-back callback was invoked while its registration lock was
  held; a callback that re-registered itself could deadlock the frame.
- Mutex locks in the platform bridge used `.unwrap()`, which would abort the
  process on a poisoned lock; they now recover the inner guard.
- The three path CStrings handed to `FlutterEngineRun` were dropped when
  startup returned while the engine retained the pointers; they are now
  leaked deliberately (once, at startup) to stay valid for the engine's life.
- A failed FPS export left an `IS_PENDING` MediaStore row behind; the pending
  flag is now cleared in a `finally` block so no orphaned entry survives.
- The 500 ms backend telemetry poll no longer runs while the app is
  backgrounded; visibility is tracked from the activity lifecycle and
  on-demand refreshes still go through.

### Added

- Kernel-manager-style status notification statistics. The daemon now
  computes deep sleep as the `CLOCK_BOOTTIME` minus `CLOCK_MONOTONIC` gap
  (exact suspended time, no `/proc/uptime` dependency) and keeps a debounced
  battery capacity ring buffer from which it derives the discharge rate
  across the latest non-rising run only (charging splits the window). The snapshot
  carries `power_mw` (live |V·I|), `deep_sleep_ms`, `deep_sleep_pct` and
  `drain_pct_per_h`; the notification shows deep sleep with its total,
  awake share, drain rate, live power labelled charging/using, and the last
  measured screen-off drain. The app-side `/proc/uptime` read, which always
  returned 0 at app UID, is gone.

## 1.23.0

### Changed

- Status notification text now mirrors the decompiled RedFox Prism battery
  notification layout: multi-line "Screen On / Screen Off / Deep sleep /
  Awake" body with a battery drain line, collapsed to a single dot-separated
  line in the shade and expanded fully via BigTextStyle. Labels and
  line structure match Prism; measurement stays Dash's in-process method.
- Release codename updated to **Sphinx**.

## 1.22.0

### Changed

- Release codename updated to **Chimera**.

## 1.21.0

### Added

- Status notification (RedFox Prism style): a persistent low-priority
  notification showing screen on and off time, deep sleep share and battery
  drain per hour, measured in the app process from screen broadcasts,
  `/proc/uptime` versus `elapsedRealtime`, and BatteryManager properties.
  Tapping it opens the FPS recording screen. Enabled from Settings →
  "Status notification".

- Adaptive CPU scaling diagnostics: `GET profile.scaling` reports the live
  profile, CPU target, thermal headroom, hysteresis mode and band, bias, and
  the sampled CPU telemetry. `SET perf.hysteresis <low> <high>` tunes the
  hysteresis band at runtime (validated).
- GPU preset cards show an "Adaptive CPU · GPU uncapped" subtitle on Extreme
  Beast and Gaming Dynamic, with TalkBack semantics on the whole card.
- README documents the adaptive scaling model and its tuning commands.
- Release codename updated to **Hydra** (many-headed adaptive scaling).

### Changed

- Profile adaptive events are logged to the daemon diagnostics log
  (`DASH_PROFILE_ADAPTIVE`) for on-device monitoring.

## 1.20.0

### Added

- Adaptive CPU scaling for the Extreme Beast and Gaming Dynamic profiles,
  driven by thermal headroom, CPU core count and a profile bias. GPU remains
  uncapped at the hardware maximum for these profiles.

## 1.19.0

### Added

- FPS recording: RedFox Prism parity. The session detail now shows 5% low,
  variance, relative smoothness (samples within ten percent of the average),
  jitter %, 99% frame time and jank count (frames slower than 1.5× the mean
  frame time), alongside max/min/average and 1% low.
- FPS recording: per-session description/notes, edit, delete one session, and
  clear-all-history.
- FPS recording: save the graph as a PNG and export the session CSV to public
  storage (MediaStore) from the detail screen, in addition to clipboard copy.
- A Quick Settings tile ("Record FPS") that starts and stops manual recording
  and reflects the daemon state.
- Hardware telemetry recorded with every sample: CPU load/MHz, GPU load/MHz,
  battery temperature/level/power, CPU/GPU thermal-zone temperature, system
  and package RAM, and resolution. Each session stores downsampled series for
  graphing plus averages and maximums.
- Auto-record: automatically starts a session when a foreground game appears
  and saves it when the app leaves, requiring two consecutive samples; launchers,
  system UI/settings/permission/installer and Dash itself are excluded.
- New commands `SET app.fps.auto`, `SET app.fps.note` and `ACTION app.fps.delete`.

### Changed

- FPS sessions store Prism-style stats and telemetry series; old JSONL rows
  without the new fields still load (`#[serde(default)]`).
- The FPS history graph can switch between FPS, frame time, CPU/GPU load, GPU
  MHz, battery temperature, power and RAM series.

## 1.18.29

### Fixed

- FPS recording: a session is stamped and named from the game it is filed
  under, not from the moment the switch was flipped, so a recording armed in
  Settings starts when the game appeared and the history list shows the right
  time.
- FPS recording: the live status (elapsed time, sample count, average) now
  describes only that game instead of blending samples taken in Settings and
  in the game that followed.
- FPS history: trimming the stored sessions back to the newest 200 keeps the
  file private instead of rewriting it with the default mode.
- FPS history: the session detail header no longer overflows on narrow
  screens, and opening the history no longer calls `setState` during
  `initState`.
- FPS history: a session with a non-numeric series or rate is read as zero
  instead of crashing the screen.
- The daemon logs a failure to start the FPS sampler instead of dropping it
  silently.

## 1.18.28

### Added

- FPS recording: "Record FPS sessions" in Settings arms a sampler in the
  daemon that reads the foreground frame rate twice a second until it is
  turned off. Recording is independent of the overlay.
- FPS history: sessions are grouped by game and kept across restarts, with
  average, minimum, maximum, 1% low and slow-sample share, plus a hand-painted
  frame-rate graph. A running session can be stopped and saved from here, and
  any session exports to the clipboard as CSV.
- A session labelled by the package that contributed the most samples, so a
  recording started in Settings is filed under the game that followed rather
  than under Dash.
- The daemon keeps the newest 200 sessions in `fps_sessions.jsonl` beside its
  other state, capped at an hour of samples per session.

## 1.18.27

### Fixed

- FPS overlay: the per-game position switch now reaches the Android service
  and actually disables foreground-package position switching when off.
- FPS overlay: `FLAG_NOT_TOUCH_MODAL` keeps all touches outside the chip
  passing through to the game.

## 1.18.26

### Fixed

- FPS overlay: the service no longer crashes at startup when the per-game
  position store is empty. `JSONObject.names()` returns null on an empty
  object, so iteration threw a NullPointerException before the first chip
  was ever attached.

## 1.18.25

### Added

- FPS overlay customization: the chip can be dragged anywhere on screen
  (double-tap cycles S/M/L size), and the settings screen gains sliders for
  overlay size, opacity and corner radius plus an accent-color picker and a
  per-game position memory switch. Positions are remembered per foreground
  package when the tracker is on.

### Fixed

- FPS overlay: a package readout of `null` (the tracker being off) is no
  longer printed as a package name on the chip.

## 1.18.24

### Fixed

- FPS overlay: the overlay now reads the live per-surface frame rate from
  `fstb_frs_info` on the Dimensity 9400 (mt6991) and newer MediaTek trees,
  instead of falling through to `unavailable` when the status node is empty.
  The pid is resolved to its package to keep attribution when the foreground
  tracker is on, and the busiest non-system surface stands in when it is off.
- FPS diagnostics: the card now reports `fpsgo/fstb/fstb_frs_info` as the
  source node instead of `unavailable`.

## 1.18.23

### Added

- The FPS overlay now shows battery temperature, GPU load and clock, and the
  CPU clock beside the frame reading, and labels the foreground package the
  reading belongs to. All of it arrives in a single daemon round-trip per poll.
- A Frame rate card in Diagnostics: the foreground app, the reading with its
  low-1% and minimum, dropped frames, the source node, and the sensors.
- The GPU card in Diagnostics reports its live load.
- Frame metrics low-1%, minimum and dropped frames, parsed from the vendor
  frame nodes but previously unused.

## 1.18.22

### Added

- FPS meter overlay: an on-screen frame-rate readout with its own appearance
  settings, accessible from the application settings.

### Fixed

- Per-app recovery no longer locks the daemon on a stale journal entry. A
  control the platform had already moved (the Beast OPP lock while the GPU
  was idle) aborted recovery, which left every per-app command refused with
  "waiting for recovery" and the global GPU write refused in turn because the
  foreground profile still owned the control. Each entry now restores
  independently: a failed entry is pruned and named in the daemon error
  instead of aborting, and the per-app path is marked ready either way, so
  resetting the profiles and taking the controls back always works.
- The Beast OPP "armed" state is no longer reported as a failed write. The
  preferences are stored and the background guard locks the top operating
  point when the GPU becomes active, so it is now a diagnostic warning.

### Changed

- Module and application build in GitHub Actions on every release tag, signed
  with the recorded release certificate and published with its checksum.
- Release codename kept at **Cerberus**.

## 1.18.21

### Changed

- Release codename updated to **Cerberus** (mythological guardian).
- Touch HAL rework: removed dead `apply_dash_touch_hal_profile` path; Dash branch
  now calls the real Xiaomi TouchFeature HAL sequence (game mode, active mode,
  response calibration, super-report) so vendor modes reach
  `vendor.xiaomi.hw.touchfeature-service`.
- GPU thermal borrow: Gaming Dynamic / Extreme Beast can borrow the vendor's
  `thermal_ap` config (mode `MI_THERMAL_AP_MODE`) instead of the CPU-range
  `thermal-nolimits` mode. Disabled by default (`-1`); enable after on-device
  verification by setting the mode id. CPU range ownership (mode 6) takes
  precedence. Borrow is journaled via service control and restored on release.
- sconfig self-heal: `cpu_frequency_guard` now detects and restores a stuck
  `sconfig=6` (nolimits) left by a daemon restart or lost save. Fresh-boot `-1`
  sentinel normalized to `0` prevents false positives.

### Fixed

- Touch HAL modes (game 0, active 1, response 2-6, super-report 202) now
  applied on Dash where HTSR node exists — previously skipped entirely.
- Thermal mode 6 no longer sticks after daemon restart or save loss.

## 1.18.20

### Changed

- Release codename updated to **Hyperion** (moon of Saturn).
- GPU devfreq paths updated with dynamic discovery for MT6991/Immortalis-G925.
- Touch sysfs paths updated with multi-driver support (Xiaomi touch, NT38771, Goodix).
- Display feature dynamic_fps path with dynamic discovery via mi_display class.
- Added serde Deserialize derive to PersistedState for IPC serialization.

### Fixed

- Fixed Rust compilation errors from generic type parameters in const helper functions.
- Fixed borrow checker issue in PersistedState default implementation.
- Fixed module version to match release tag (v1.18.20-dash).

## 1.18.19

### Changed

- Release codename updated to **Atlas** (moon of Saturn).
- CPU frequency guard now respects per-app CPU range ownership, preventing global settings from overwriting per-app frequency ranges.
- Persisted state is now written and read back from one table of fields, so a setting cannot be saved without also being restored.
- The binder FFI module moved out of the daemon's main file into its own, matching the file layout the project documents.
- A Rust check workflow runs formatting and lint on every pull request and push to main.

### Fixed

- Added final verification step in CPU frequency apply to catch thermal daemon overrides.
- The daemon no longer accepts every application as a peer when it cannot tell which application it is. A missing or unreadable app UID now rejects the connection instead of falling back to SELinux alone, and the module still exports the UID it resolved before the daemon starts, so the app itself is unaffected.
- Added an IPC peer-UID policy test that fails when a missing `DASH_APP_UID` is treated as permissive.

## 1.18.18

### Changed

- Release codename updated to **Phoebe** (moon of Saturn).
- Per-app profile foreground detection now uses AccessibilityService (RedFox Prism style) for real-time app switching.

### Fixed

- Fixed 10 lock poisoning panic risks by replacing `.expect("poisoned")` with graceful error handling.

## 1.18.17

### Changed

- Release codename updated to **Selene** (Greek goddess of the moon).
- Per-app profile updates now merge with existing profiles, preserving CPU frequency ranges and other controls when only specific settings are updated.

### Fixed

- Fixed 10 lock poisoning panic risks by replacing `.expect("poisoned")` with graceful error handling.
- Fixed too_many_arguments warning in bypass policy by introducing `PhaseInput` struct.

## 1.18.16

### Changed

- The vendor's own EB DVFS policy is taken into account. The daemon reads the
  EB policy of the device, switches it off for a tuned profile, and puts the
  vendor's policy back when the profile is released. The health report says
  whether the vendor's policy is in force, so a profile that stays slower
  than the profile asked for has an answer.
- The touch sampling rate is read from the node more carefully. The node
  answers with a partial line now and then, so the daemon reads it several
  times and only takes a rate that the node repeats. A rate that is out of
  the range the panel takes is not used.
- The display features are asked for in the module's own context as well. A
  service that is not there is told apart from one that is before anything
  is sent to it, and the transaction is asked for again in the private form
  of the vendor route. The health report says which route the daemon used,
  and the report says so as well.

### Fixed

- The high sampling rate is applied through the node when the node takes it,
  and through the ROM's own setting when the node does not take it. The
  setting the user had is put back when the profile is released.
- A binder that is not alive is dropped instead of being sent to. The
  completion for such a binder has been seen to fault, and it faults on a
  binder thread, which took the whole daemon with it.

## 1.18.15

Pre-release.

### Changed

- The Telegram announcement is short. It says what the build is and what
  changed in it, and the whole changelog stays on the release page.
- A dropped connection to the Telegram API no longer fails the release. The
  release is published before the announcement is sent, so a failure there is
  reported and is not taken as a failed build.

### Fixed

- The changelog of the port's own versions has its headings back. Each new
  version had replaced the heading of the previous one, so the entries of
  1.18.9 to 1.18.13 sat under the heading of the version above them.

## 1.18.14

### Fixed

- A crash in the daemon is written to a crash log that is kept open. The report
  is written with write() only, so it cannot deadlock in a fault that happened
  while a lock was held. A daemon that never dies is a device with no controls
  at all, which is worse than a daemon that restarts.
- The exported report carries the crash log. The answer to "where did it crash"
  is in the report the user already knows how to make.

## 1.18.13

### Fixed

- The global profile is restored before the per-app profile is applied. The two
  write the same controls, so a per-app profile that was applied first and
  then overwritten by the global profile is a per-app profile that never takes
  effect. The order matters most after a daemon restart, which is when the
  global profile is restored.
- A per-app profile is written again when the platform takes its controls back.
  The power HAL publishes its own GPU state and the stock ROM re-asserts the
  touch rate, so a profile that was only written once was not a profile that
  was in effect.

### Changed

- The health report says which app holds which controls. It also says whether
  the hardware still has them, because a profile that is listed but that the
  platform has taken back is not in effect, and the difference between the two
  is what could not be seen before.

## 1.18.12

### Fixed

- The daemon only asks the vendor services when it can reach them. The module's
  daemon runs in the module's own context and does not see the vendor service
  manager, so a vendor service it asked for came back as a pending binder
  whose completion has been seen to fault and take the daemon with it. The
  ROM-native daemon, which runs as a system service, can reach them and still
  asks.
- A crash in the daemon now says where it happened. The daemon is the root of
  every control on the device, and a fault that only showed up as the module
  restarting it could not be found.

## 1.18.11

### Fixed

- The daemon no longer dies on this platform. The daemon runs in the module's
  own context and cannot reach the vendor services, so a service it asks for
  comes back as a pending binder, and the NDK's completion for a pending
  binder has been seen to fault on a binder thread. Every vendor interaction
  now happens in a forked child, and a service that is only looked up is
  looked up without a class, so nothing can be dispatched into the daemon.
- The Novatek NT38771 panel is recognised from the touch bridge. It is
  recognised from the touch bridge's own class device and from the Novatek
  firmware strings, so the panel is known even when the firmware version file
  does not name it.
- The touch report rate is read back until it agrees. The node's output is
  produced per read, and a read that lands while the value changes returns a
  part of it, which was read as a failed write.

## 1.18.10

### Fixed

- A fault in the vendor services no longer takes the daemon with it. The vendor
  touch service transaction was faulting inside the daemon, and the daemon was
  restarted in a loop; every restart re-applied the global profile, so a
  per-app profile appeared and disappeared. Dash's stock ROM drives the touch
  feature modes, so the daemon drives only the report rate and leaves the
  modes to the ROM that owns them.
- A vendor transaction that does fault is reported as a failed feature. The
  transaction runs in a forked child and only its result is taken back,
  instead of the daemon being restarted in a loop.
- The global guard leaves the controls a per-app profile is holding alone. The
  guard restores the global profile, so it was writing over the per-app
  profile's GPU, CPU and touch settings, and the per-app profile was applied
  and then immediately overwritten.
- The touch report rate is read back correctly. The node reads `report_rate:
  240`, so the value is taken from after the label.

## 1.18.9

### Added

- Export the diagnostics report to a text file. The daemon writes it to
  `Downloads/Dash-Essential`, or to its own state directory when the storage
  is not there, and the path is shown and copied.
- Credits on the support screen and on the release page.

### Changed

- The support links point at this port's repository and at the @PocoX8ProMaxID
  Telegram community.
- The release page reads as a page. It says what the build is, what changed, how
  to install it, how to check the download, and who made it.

### Fixed

- The Telegram announcement is cut to the size the Telegram API accepts. A long
  changelog section no longer fails the release.

## 1.18.8

### Fixed

- A per-app profile is applied control by control. A control the hardware
  refuses no longer takes the whole profile down with it, so a profile asking
  for a GPU setting and a touch setting no longer loses the GPU setting
  because the touch setting could not be taken. The refused controls are
  reported by name and reason, in the per-app status and in the logs, and a
  control whose original could not be read is never written.
- Touch profiles drive the panel through Dash's own high touch sampling rate
  knob, `/proc/xm_htc_report_rate`, the node the stock ROM's power HAL and
  Settings toggle use. The Novatek panel has no THP timing block, so the
  search for one could only fail, and that failure used to roll the per-app
  profile back.
- The touch feature modes Dash's own ROM uses, game and active, are the
  required ones. The response calibration and super touch modes are Xiaomi
  panel extras that this panel may not implement, so they are requested but
  not required, and the ones the HAL refuses are reported.
- The effective GPU ceiling is read from the driver in hertz, from the
  thermal summary as well as from the power policy status.

## 1.18.7

### Added

- A Health & Logs screen. The daemon keeps a bounded, ordered history of
  every control it applies, every command the app issues and every failure,
  and the screen shows it with the live state of each feature. Nothing on
  the screen changes a setting.
- A per-feature health report: the GPU profile and whether it is applied,
  armed or capped, the platform's own GPU ceiling and the service that set
  it, the state of the per-app controls, and what the platform's game
  services are holding.
- The platform's game services are reported. MediaTek's game driver and
  Xiaomi's task turbo publish their own GPU limits, so a per-app profile and
  a game in the foreground compete for the same nodes. The conflict is now
  recorded with the command that ran into it.

### Fixed

- A profile the platform holds below its target is no longer reported as a
  failure. The thermal service holds the GPU at 1430 MHz while the ladder's
  top is 1612 MHz, so the Extreme Beast profile never verified, was re-armed
  on every guard tick, and kept the GPU profile from being changed away from
  it. A profile whose own writes landed is now reported as armed and capped,
  with the service that caps it named, and the guard leaves it alone.
- A per-app profile that selects Extreme Beast is applied instead of
  silently falling back to the global profile, for the same reason.
- The background guard only writes the GPU nodes that have actually drifted,
  and it records what it corrected. Rewriting the whole profile on every tick
  fought the platform's own services and hid which write had mattered.
- Foreground detection for per-app profiles no longer waits on the
  framework. A resume event names the app that took the foreground, and it
  is used directly, so a profile applies as the app opens. The framework's
  own summary is still read when an event cannot describe what changed.

## 1.18.6

Codename: Astraea. The first port of Rodin Essential v1.18.5 to the
MediaTek MT6991 `dash` platform (POCO X8 Pro Max / REDMI Turbo 5 Max).

This is a pre-release: it is built from this tree and published so the port
can be exercised on hardware. It carries a development signing identity, so
it is not updatable over a release-signed installation and is not offered as
the latest stable build.

### Added

- The GPU operating-point ladder is read from the driver at
  `/proc/gpufreqv2/gpu_working_opp_table`. Dash's ladder is unevenly spaced
  and its index space is not the Mali devfreq table's, so the upstream 26 MHz
  index formula was replaced with a resolution against the published ladder.
  A request the ladder cannot satisfy is reported instead of written as a
  guessed index.
- The Mali cooling device is resolved by its cooling type
  (`devfreq-48000000.mali`) instead of a fixed `cooling_device3` index,
  which is probe-order dependent.
- The ladder's 24 middle slots all report 1430 MHz, so a 1430 MHz floor
  resolves to the last of them and a 1430 MHz ceiling to the first. The
  MediaTek firmware's `THERMAL_EB` row caps at the first of those slots, so
  the firmware's thermal ceiling is 1430 MHz while the ladder's top
  operating point is 1612 MHz.

### Changed

- GPU bounds retargeted to Dash's ladder: 338-1612 MHz with a 598 MHz Battery
  Saver ceiling, against the upstream target's 260-1300 MHz and 598 MHz.
- The GPU devfreq node is `48000000.mali`, the UFS devfreq node is
  `16810000.ufshci`, and the DVFSRC devfreq node lives under
  `/devices/platform/1c013000.dvfsrc` rather than under `/soc`.
- Panel backlight is read from `/sys/class/leds/lcd-backlight`; Dash's
  backlight class is empty.
- Native display baseline is 1280 x 2772 at 520 dpi, against the upstream
  target's 1220 x 2712.
- The Novatek NT38771 panel is recognised alongside the upstream target's
  Goodix and FocalTech panels.
- The application package, root module id, SELinux types and state
  directories moved into the `dash_*` namespace.

### Known issues

- Dash's stock kernel publishes no bypass-charging node, so the
  bypass-charging feature reports itself as unsupported. The charge-current
  limit still works.
- The charge-current tiers keep the upstream calibration. Their absolute
  ceiling comes from the vendor charger configuration, which is not part of
  the public ROM dump, so it needs confirming on the target hardware. The
  daemon verifies every write against its readback and reports a clamped or
  rejected value rather than pretending it applied.

## 1.18.5

Codename: Aurora.

### Added

- Per-App Controls for individual touch response, refresh rate, CPU core/range/
  governor and GPU settings. Profiles default to Follow global; the master
  switch starts off. Saved profiles work independently of the app and restore
  previous global/ROM controls when leaving the foreground app or disabling
  overrides. Includes app icons, search, optional system-app visibility and
  individual/reset-all actions.
- Memory DVFS & UFS hub with LPDDR5X/UFS 4.0 driver readings, Dynamic Range,
  Exact Lock, supported-frequency sliders and OEM Reset. Session controls
  survive app closure but restore originals on daemon restart or reboot.
- Bypass Charging Quick Settings/Control Center tile with matching icon,
  on/off state feedback and long-press access to Charging Control.
- Connected page transitions, predictive Back previews on supported Android,
  touch-following lighting, spring press feedback and consistent haptics.
- Rotating colour-accented Control Hubs headlines.

### Improved

- Home/Control Hubs layout, glass headers, light-mode card boundaries, dividers,
  icons, typography and readable descriptions throughout the interface.
- Dock dragging/tab switching, page opening/Back motion, gesture cancellation,
  slider value indicators, feedback-card clearance and keyboard/navigation insets.
- Per-app foreground ownership and global/ROM restoration, transient CPU core
  write handling, bounded asynchronous control requests and Android rendering
  surface lifecycle handling.
- AOSP and unpacked-ROM integration with scoped charging-parent traversal,
  Per-App Controls and subsystem policy, current framework-adapter validation
  and updated porter instructions.

### Removed

- Double Tap to Wake controls and daemon handling. ROM ownership is unchanged.

Full user-facing release notes: [v1.18.5 — Aurora](docs/releases/v1.18.5.md).

## 1.18.4

Released on 4 October 2026.

### Added

- Kernel-supported bypass charging with Immediate and 20/40/80/90% threshold
  choices, persisted independently of the app, and measured status reporting.
- Whole-app hardware-control pause and reset controls.
- OEM Control choices for touch sampling, display colour and temperature.
  Fresh or missing settings leave those features under ROM ownership; existing
  explicit choices remain saved.
- System Colors: system-wide Material You palettes with custom seed colours,
  wallpaper-based colours, palette styles, fine-tuning and reset controls.
- An unpacked-ROM integration package with partition copy destinations,
  filesystem metadata, certificate-bound application policy and a full porter
  guide. It contains Rodin-only policy additions and a merge tool using the
  porter's own target ROM policies, not whole-ROM replacement policies.
- AOSP integration instructions and a scoped platform-policy preparation helper
  for the native touch timing interface.

### Fixed

- Touch ownership release is serialized with wake and boot restoration so an
  older queued restore cannot resurrect a fixed profile after selecting OEM.
- Display OEM Control stops future overrides without forcing a guessed stock
  colour mode. The current appearance may remain until the ROM reapplies it.
- Hardware reset invalidates applied-state caches, and bypass verification is
  retained across page changes without redundant unchanged kernel requests.
- Dock clearance and card text wrapping improve readability. App-facing
  descriptions use the full Rodin Essential name.
- Refined Home, Control Hubs, Support, charging cards, confirmation dialogs and
  haptics, including a continuous bypass-threshold selector.
- Root-module migration handles the signing-key rotation for user-installed
  copies while preserving daemon settings. Application-local preferences reset
  during this one-time migration; differently signed ROM-native updates remain
  rejected rather than bypassing Android package identity.
- ROM application policy uses certificate-bound IPC, normal application MCS
  isolation and scoped daemon hardware permissions. Policy tests no longer
  treat a runtime-mode compile as a strict neverallow pass.
- App, daemon/host packages, module metadata and About label are synchronized
  at 1.18.4 / code 11804. The matching IPC protocol remains 13.6.
- System Colors now writes the version-correct Android Monet contract: the
  legacy palette/accent pair on Android 12 and palette/style fields on Android
  13 and newer.
- Wallpaper mode now restores Android's explicit `home_wallpaper` source so
  the palette follows later wallpaper changes.
- Custom palette changes require verified native resource regeneration.
  Settings-only changes on incomplete OEM implementations are rolled back and
  reported as unsupported instead of being presented as applied.
- Palette readback uses a longer bounded settle window for slower OEM overlay
  transactions while preserving conflict detection and rollback safety.

## 1.18.3

### Fixed

- Restored the complete v1.18.0 Touch Response pipeline: native 240/480 Hz
  timing for the 250/500 profiles and the verified one-millisecond Android
  output scheduler for the 1000 profile.
- Preserved the authenticated reverse and privileged-loopback transports,
  bounded framework startup, transactional persistence, and daemon-first boot
  ordering that prevent a healthy KernelSU Next or Magisk backend from
  appearing Offline.
- ROM-native 1000 Hz output now opens the dedicated Rodin input device directly
  and no longer requests `SYS_PTRACE`, `DAC_OVERRIDE`, or `DAC_READ_SEARCH`.
  This removes the Android 17 platform-neverallow conflicts without granting
  the application root or privileged Android identity.
- AOSP policy validation now distinguishes pre-existing OEM platform-policy
  diagnostics from violations introduced by the Rodin integration while still
  rejecting any Rodin neverallow failure.
- Application, Rust workspace, KernelSU/Magisk module, manifest, interface, and
  release metadata are synchronized at version 1.18.3 / code 11803.
- The KernelSU/Magisk installer now supports signature-compatible ROM-native
  installations as a reversible update layer. It preserves native state, stops
  the init-owned daemon before module takeover, and restores the ROM APK and
  native service when the module is removed. Cross-signature updates still fail
  safely without deleting application data.

## 1.18.2

### Fixed

- KernelSU Next and Magisk communication no longer depends on an
  `untrusted_app` process connecting into a root-manager SELinux domain. The
  daemon now initiates an authenticated reverse socket to the normal APK, and
  both sides verify the peer UID with `SO_PEERCRED`.
- Module Action distinguishes root-only daemon health from a connection that
  was successfully completed by the Android app.
- Root modules now provide an authenticated privileged-loopback transport for
  ROMs whose SELinux policy blocks Unix `connectto` in either direction. The
  app proves the privileged-port boundary from its own sandbox, and the daemon
  resolves the accepted client's exact package UID from `/proc/net/tcp` before
  serving hardware commands. Cached transports and a temporarily occupied
  listener port recover automatically without relaunching the app or rebooting.
- Root-module installation no longer modifies live SELinux policy or depends on
  root-manager domain names. The script-only package uses no system overlay and
  therefore requires no KernelSU metamodule.
- Root-module updates verify the APK version and official signing certificate.
  A differently signed installed copy is reported clearly and is never removed
  automatically.
- Persisted state is committed transactionally with file and directory sync, so
  an applied command cannot be reported as durable when the state write failed.
- The native daemon binds its socket and enters the accept loop before any
  framework telemetry or restore command can wait on `system_server`. Framework
  command execution is bounded, and SELinux permits only the required reply-pipe
  direction, preventing a healthy native service from appearing Offline.
- Display, GPU, CPU, UFS, charging, and ZRAM commands now reject failed or
  mismatched live readback instead of saving a false success. Touch commands
  require an accepted vendor transaction before persistence is committed.
- TouchFeature setter replies now parse both the AIDL status header and vendor
  result instead of mistaking a delivered Binder transaction for an accepted
  panel command.
- Touch Response retains the proven v1.18.0 250, 500, and 1000 profiles. Native
  modes use the 240/480 Hz timing blocks, while 1000 keeps the 480 Hz source and
  restores the verified one-millisecond Android output scheduler.
- The unused per-application profile subsystem and its package-query surface
  have been removed from the daemon, host, manifest, and interface.
- AOSP integration now preserves an explicit APK signing identity, maps that
  certificate and package to the dedicated `rodin_app` domain, labels only the
  required exact generic Mali and Goodix sysfs paths, and keeps the v1.18.0
  touch permissions isolated to the daemon policy for device-tree review.
- ROM-native policy again includes the narrowly scoped touch-HAL process and
  input access required by the v1.18.0 1000 Hz output path.
- Application, module, daemon protocol, documentation, and release metadata
  are synchronized under a new version so different payloads are no longer
  distributed under the same release identity.

## 1.18.0

### Added

- CPU Core & Frequency hub with independent frequency control for the efficiency,
  performance, and prime policies.
- Dynamic minimum/maximum ranges and exact `min = max` locks at any frequency
  exposed by the active kernel OPP table.
- Separate saved-target and live-effective readback, per-policy drift status,
  verified writes, and an OEM range reset.
- ROM-native logical-density detection and automatically scaled resolution
  presets instead of a fixed 520 DPI baseline.
- Live/selected refresh-rate telemetry and persisted custom resolution state.

### Changed

- CPU frequency requests are validated against the live driver table instead of
  accepting arbitrary values that the kernel may silently round.
- Frequency targets remain fully independent from CPU governors and GPU modes.
- CPU topology labels now identify the Dimensity 8400's three all-Cortex-A725
  groups instead of the previous generic A520/A720/X4 labels.
- Native host/daemon protocol updated to 13.3 for CPU, display, and touch-path
  telemetry.

### Fixed

- KernelSU Next and Magisk installations now generate an app-to-daemon socket
  rule for the root manager's live SELinux domain (`su`, `ksu`, or `magisk`).
  This prevents a healthy daemon from appearing Offline on ROMs that omit the
  corresponding `connectto` allowance.
- Root-module startup now reapplies the detected socket rule to the live policy
  after boot through KernelSU's `ksud` or Magisk's `magiskpolicy`. This covers
  manager builds that skip or race the early `sepolicy.rule` loader, and Module
  Action reports the result and patch engine used.
- The root-module daemon validates every socket peer with `SO_PEERCRED` and
  accepts hardware commands only from UID 0 or the exact Android UID assigned
  to the bundled Rodin Essential package.
- CPU range application now selects Rodin's OEM `thermal-nolimits` policy before
  updating the per-policy Xiaomi thermal ceiling, MediaTek PowerHAL request, and
  cpufreq limits. Exact locks remain at the full 2100/3000/3250 MHz policy
  maxima without changing a governor, and requests fail instead of being saved
  when live verification does not match.
- The previous Xiaomi thermal configuration is saved before the first custom
  CPU range and restored when the last range is reset. `mi_thermald`, AOSP
  `thermald`, and the MediaTek thermal HAL remain running throughout; the boot
  restore and drift guard also verify the live OEM configuration.
- Xiaomi's fresh-boot `sconfig=-1` sentinel is treated as the normal thermal
  configuration, allowing persisted exact CPU locks to restore before any
  explicit vendor mode has been published.
- Frequency cards show the live governor selected elsewhere in the app, provide
  clearer apply/reset guidance, and emit discrete haptic ticks while sliding.
- KernelSU Next and Magisk startup now waits for Android boot completion, then
  repeats the complete persisted-state transaction across the vendor settling
  window. Saved controls remain daemon-owned when the app is force-stopped.
- Touch persistence verifies the active THP timing instead of trusting cached
  state, so late vendor defaults are detected and corrected automatically.
- Native 250 mode now applies Rodin's dedicated TouchFeature sensitivity latch
  instead of sharing the 500-mode calibration that could silently fall back to
  roughly 135 Hz while the HAL still reported 240 Hz.
- The 1000 Hz output scheduler now discovers the actual multitouch event among
  every TouchFeature service descriptor and can attach directly to the panel
  event when FocalTech firmware does not retain a compatible service handle.
- Repeated boot and watchdog restores no longer reset an already-correct ZRAM
  device; compression, size, and swappiness changes are now idempotent.
- Resolution telemetry refreshes after framework startup, distinguishes live
  adaptive refresh from the ROM-selected rate, and no longer reports a false
  hardcoded 60/120 Hz value.
- Cold launches now present a plain application surface instead of exposing an
  oversized launcher-icon transition, while appearance loading and daemon
  startup no longer block the first application frame.
- Extracted Flutter assets and ICU data now use a deterministic content stamp.
  Unchanged runtime files are reused on later cold starts, while APK updates or
  incomplete cache files force a verified refresh before Flutter starts.

## 1.17.1

### Fixed

- GPU performance modes no longer change CPU governors or CPU frequency
  ranges. Existing CPU settings remain independent when switching GPU modes.
- Legacy CPU values written by earlier GPU profiles are migrated once without
  overwriting separately customized CPU settings.
- Vendor CPU and platform thermal services remain running in every GPU mode;
  Gaming Dynamic and Extreme Beast retain ownership only of the Mali cooling
  constraint required by their GPU policy.
- GPU profile transitions are serialized with the maintenance and dynamic
  guards, preventing the previous mode from reasserting stale values during a
  rapid mode switch.

## 1.17.0

### Added

- Complete Rust privileged daemon and command-line health client.
- Persistent CPU, GPU, touch, display, charging, ZRAM, and UFS state.
- Extreme Beast, Gaming Dynamic, Stock Balanced, and Battery Saver transactions.
- Live Mali frequency/load readback, GED state, governor, and power-policy UI.
- Native 240/480 Hz touch timing and 1 ms Android output mode.
- Goodix and FocalTech detection through the Rodin touch vendor stack.
- UFS scheduler application and verification across detected logical units.
- Motion-feel control and refined application transitions.
- Combined KernelSU Next and Magisk module with bundled unprivileged APK.
- AOSP `/product` integration bundle, init service, and split SELinux policy.

### Changed

- The APK remains an ordinary app UID; all privileged operations are isolated in
  the daemon.
- GED is profile-owned: enabled only for Gaming Dynamic and Extreme Beast.
- Profile, touch, storage, CPU, and memory settings are reapplied after boot and
  guarded against vendor drift.
- Persisted GPU profiles recover from late MediaTek power-service overrides;
  fixed-frequency restoration verifies the live target OPP before locking DVFS.
- Build output is zero-DEX, release-mode, ARM64-only, and verified for 16 KB APK
  and ELF alignment.

### Removed

- Direct live-partition mutation scripts.
- Empty privileged-permission allowlist packaging.
- Obsolete migration audits, phase markers, and proof-only build scripts.
