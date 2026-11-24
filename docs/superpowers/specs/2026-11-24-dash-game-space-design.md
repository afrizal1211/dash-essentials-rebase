# Dash Game Space — design

Date: 2026-11-24
Status: scope chosen by owner; design pending builder check.

## Intent

Build a **separate** Game Space app that looks and feels like `app-release.apk`
(`com.zkmnext.gamespace`, v1.0.0) and uses Dash Essential as its hardware
backend. Game Space owns the player-facing experience; Dash Essential owns
root access, per-app profiles, hardware controls, and the privileged daemon.
The owner chose full feature scope ("all") and selected the protected bridge
approach, not a direct daemon client.

## What the reference APK actually is

Evidence: REA `inspect_android_package` on
`/storage/emulated/0/Download/app-release.apk`, package `com.zkmnext.gamespace`
v1.0.0 (code 1), minSdk 29 / targetSdk 35, 5,642 classes, 757 resources, 78
manifest components (10 activities, 53 services, 10 receivers, 4 providers).
Its bundled `CHANGELOG_V8.md` and `language_en.xml` describe the current
design and features.

Observed design language:

- Material 3 Expressive, glass cards, blurred game-art backdrop, brighter top
  edge, lighter bottom scrim, shape-morphing navigation capsule.
- Home: four columns, three card sizes. Large game-profile card shows game art
  and live performance; medium controller card; small status/toggle cards.
  A tall Tools card opens the rest.
- Three modes with distinct transitions: Explore (phone/tablet),
  Handheld (landscape), Gamepad (console layout with button legend).
- Persistent widget panel with FPS, CPU/GPU gauges, performance mode,
  brightness, volume, capture, charge, monitor, crosshair, RGB, network,
  thermal, Quick Settings and Now Playing.
- Side/game-bar overlay, floating FPS/monitor, per-game profiles, music with
  a draggable dot, screen recording, macros, gyro, crosshair, and shortcuts.
- Settings groups: profiles, language, permissions, data, support, appearance,
  tune, charging and experiments.

## Goals

- Feature parity with the reference at the user-facing level, with every
  hardware control routed through Dash Essential.
- Keep Game Space non-root. No new daemon trust boundary, no new SELinux
  domain, no direct access to Dash's IPC sockets.
- Preserve Dash Essential's 40,960-byte platform DEX cap.
- Reuse Dash's existing command set and per-game profile model.
- No new pub dependencies in Game Space; platform channels use Android APIs.

## Non-goals

- Replacing Dash Essential or duplicating its daemon.
- Claiming parity with vendor-proprietary Xiaomi Game Turbo internals. The
  reference app is the design reference, not a source to copy.
- ROM flashing, root provisioning, or signing-key changes in this design.
- Releasing a version or tag; that is a later owner decision.

## Constraints

- Dash Essential app is non-root and signature-protected bridge only.
- The bridge must be guarded by a `signature` permission; Game Space and Dash
  Essential must share the same signing key. Both apps must therefore be
  built by the owner's release pipeline.
- Dash's platform DEX must stay ≤ 40,960 bytes. Bridge code is added as
  methods on the existing `DashActivity`, not as a new platform class.
- Game Space uses normal Flutter packages and plugins; no zero-dependency rule.
- Wire commands are UTF-8, max 4,096 bytes for input, 1,048,576 bytes output
  (existing FFI contract).
- Bridge negotiation calls `GET app.capabilities` first. A missing or failed
  bridge puts Game Space into a clearly labelled local-only basic mode; it
  never silently pretends a Dash control worked.
- Overlay ownership: Game Space builds and owns its game bar, music dot,
  crosshair, gyro/macro and quick-settings overlays. Dash keeps ownership of
  the FPS chip and the hardware-backed monitor; Game Space arms it through the
  bridge and reads its values from `GET app.fps.light`. No duplicate FPS
  service.
- Full import/export and the new privileged commands ask for confirmation in
  Dash's own UI before the bridge executes them.
- Game Space package: `com.nrsqxw.dashgamespace` (builder call).
- Game Space lives in its own GitHub repository `afrizal1211/dash-game-space`
  (owner decision 2026-11-24). This repo owns only the Dash bridge/daemon side.

## Approaches

1. **Protected bridge through DashActivity (chosen).** Dash declares a
   signature permission and an explicit bridge action on `DashActivity`.
   Game Space sends a command intent and receives a result intent. Dash
   forwards the command through its existing native host bridge to the daemon.
   Safest: no new root surface, no daemon auth change, minimal DEX change.
2. Direct daemon client. Rejected: requires widening daemon trust to a second
   app UID and duplicating host bridge code.
3. Deep-link only. Rejected: cannot apply hardware controls from Game Space.

## Architecture

### Bridge (in Dash Essential)

- Manifest: `<permission android:name="...permission.BIND_GAME_SPACE"
  android:protectionLevel="signature"/>`; `DashActivity` gets an intent
  filter for `io.github.neeschal.dashessential.GAME_SPACE_BRIDGE` and the
  permission.
- Bridge entry: an ordered-broadcast `BroadcastReceiver` nested inside
  `DashActivity` (allowed by the DEX class check). Game Space sends
  `sendOrderedBroadcast` with a command extra; Dash reads it, calls
  `nativeGameSpaceCommand(cmd)`, and sets the result data. This avoids
  `startActivityForResult`, which cannot work with `DashActivity`'s
  `singleTask` launch mode. No new top-level platform class, no UI foreground.
- Host bridge JNI: `Java_..._DashActivity_nativeGameSpaceCommand` calls a new
  `dash_game_space_command` FFI that uses the existing allowlist and
  `request(command)`. Only commands in an explicit Game Space allowlist are
  accepted. Returns JSON `{"ok":true,"result":...}` or
  `{"ok":false,"error":...}`.
- Allowlist (initial): `GET app.list`, `GET app.capabilities`, `GET snapshot`,
  `GET app.fps.light`, `GET app.fps`, `GET app.fps.record`, `GET health`,
  `GET profile.scaling`, `GET save.bundle`, `SET app.profile <pkg> <json>`,
  `SET app.enabled <pkg> <0|1>`, `SET charging <mode>`,
  `SET charging.bypass <0|1>`, `SET touch <0..7>`, `SET perf <mode>`,
  `SET gpu.gov <name>`, `SET cpu.gov <policy> <name>`,
  `SET io.scheduler <name>`, `SET display.color <v>`, `SET display.temp <v>`,
  `SET display.sunlight <v>`, `SET display.silky <v>`,
  `SET app.fps.auto <0|1>`, `ACTION app.fps.record <0|1>`,
  `ACTION import.chunk <idx> <data>`, `ACTION import.apply`.
- New privileged commands for full parity (owner approved): `SET system.wifi
  <0|1>`, `SET system.bt <0|1>`, `SET display.brightness <0..255>`,
  `SET audio.volume <stream> <0..max>`, and a single-session touch-injection
  command `ACTION input.inject <json>` used only by Game Space's opt-in
  crosshair/macro/gyro panels. Each writes through the daemon, is bounded,
  and is auto-released on foreground change or Game Space disconnect. Touch
  injection is never persistent and needs an explicit per-session arm.
- Dangerous full import/export commands require an explicit user confirmation
  inside Dash. Ordinary telemetry and SET commands do not.

### Game Space app

- Flutter UI, no new pub packages. Android platform channel for audio,
  MediaProjection capture, notifications, overlay windows, Wi‑Fi/Bluetooth
  toggles, and bridge intent calls.
- Build path: standard Flutter APK in `game-space/`, own Gradle pipeline and
  engine bundle. It is a normal app, not part of the pinned zero-DEX/16K root
  module pipeline. The 40,960-byte cap applies only to Dash's platform DEX.
- Local storage: one JSON file for games, profiles, widget layout, music
  playlist, settings and session history. Game Space backup is its own file;
  Dash's `GET save.bundle` data stays a separate file. Two independent
  exports, each restorable on its own.
- Navigation: Explore / Handheld / Gamepad modes, four-column adaptive home,
  glass cards, navigation capsule, Tools tab, search.
- Screens: Home, Games, Profile editor, Tune (performance/display/renderer),
  Widgets, Monitor, Music, Capture, Tools, Settings, About, Changelog.
- Overlays: game bar, floating FPS/monitor, music dot, crosshair, gyro/macro
  panels, quick settings. Each is an opt-in foreground service with
  `SYSTEM_ALERT_WINDOW` and explicit user enablement.
- Dash-backed cards and widgets call the bridge; unavailable commands render
  as "unsupported on this Dash version" rather than fake values.

## Feature mapping (full scope)

| Reference feature | Game Space implementation | Dash dependency |
|---|---|---|
| Game lobby, add/remove/launch, auto-detect | App list + usage stats; bridge to `GET app.list` | `GET app.list` |
| Per-game profiles and default profile | Profile editor; push via `SET app.profile` | daemon profile engine |
| FPS chip, live CPU/GPU/RAM/BAT | Existing Dash overlay, armed by bridge | `GET app.fps.light`, overlay service |
| Performance/touch/display/GPU/charging tune | Widgets and Tune tabs | existing SET commands |
| Quick settings | Android APIs where public, bridge for Wi‑Fi/BT/brightness/volume/perf | new bridge commands + platform APIs |
| Music + floating dot | MediaSession + local files, platform channel | none |
| Screen recording | MediaProjection foreground service | none |
| Crosshair, gyro, macros, keymap | Opt-in session overlays; touch injection via new bounded daemon command | `ACTION input.inject` |
| Game bar / side panel | Overlay service; hosts Dash-backed widgets | bridge |
| Gamepad mode and prompts | InputManager device listener | none |
| Thermal/adaptive experiments | Read-only sensor view + Dash-backed controls | `GET health`, SET commands |
| Backup/export/import | Local JSON export/import | Dash save.bundle for Dash data |

## Delivery phases (one plan, ordered)

1. Repo skeleton, bridge contract, permission/signing, empty app shell that
   proves the bridge round-trip.
2. Visual system and navigation: Explore home, cards, capsule, modes, theme.
3. Games, profiles, launch, default profile, Dash-backed tune pages.
4. Overlays: game bar, floating FPS/monitor, quick settings widgets.
5. Media, capture, tools: music, recording, crosshair/gyro/macro panels.
6. Gamepad mode, widget editor, search, settings, backup, changelog.
7. Verification, DEX budget check, CI, release (separate owner decision).

## Builder decisions already made

- Same signing key required; signature permission, not a user-granted toggle.
- Ordered broadcast nested in `DashActivity` carries bridge commands; no
  `startActivityForResult`, no new top-level platform class.
- Bridge is a generic command forwarder with an allowlist, not one method per
  feature; this keeps the DEX cost bounded.
- Full parity includes new privileged daemon commands for Wi‑Fi/BT, brightness
  and volume, plus a bounded, per-session touch-injection command; the owner
  chose this over placeholders.
- Import/export and all privileged commands require explicit confirmation in
  Dash. Ordinary telemetry and SET commands do not.
- Game Space backup and Dash backup are two independent files.
- Game Space owns its non-FPS overlays; Dash owns the FPS chip.
- Standard Flutter APK in `game-space/`; the custom engine pipeline is not
  used by Game Space.

## What remains to the builder

- Exact terminal colors, card radii and motion curves are to be matched from
  the reference APK during implementation; the written description is the
  contract, exact pixels are not.
- The release key and owner-side signing pipeline are supplied by the owner.
