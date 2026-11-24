# Dash Game Space Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Build a separate Game Space app that mirrors the reference APK's design and uses Dash Essential as its protected hardware backend.

**Architecture:** Dash Essential gains a signature-protected ordered-broadcast bridge plus new bounded privileged commands. Game Space is a standard Flutter APK under `game-space/` that calls the bridge through an Android platform channel, owns its own non-FPS overlays, and falls back to a labelled local-only mode when Dash is absent.

**Tech Stack:** Rust (daemon/host FFI), Java (platform bridge), Flutter/Dart (new app), Android platform channels.

**Spec:** `docs/superpowers/specs/2026-11-24-dash-game-space-design.md`

## Global Constraints

- Dash platform DEX stays ≤ 40,960 bytes; bridge code is methods/nested receiver on `DashActivity`, never a new top-level class.
- Game Space and Dash Essential share one signing key; bridge uses a `signature` permission.
- Bridge input ≤ 4,096 bytes, output ≤ 1,048,576 bytes, UTF-8.
- Game Space may add normal Flutter pub dependencies and plugins; the no-new-dependency rule applies only to Dash Essential.
- No device tests locally; Flutter and Java module build are CI's job.
- Local Rust gates: `cargo fmt --check`, `cargo clippy -p dash-essential-daemon -- -D warnings`, `cargo test -p dash-essential-daemon`.
- Known unrelated daemon test failure: `app_runtime::tests::a_conditional_profile_takes_over_when_no_app_is_in_front` (device-only touch-node permission).

## Review Focus

- Signature bypass: a non-same-signed app must never reach the bridge → manifest permission test plus DEX class check.
- `singleTask` Activity result trap: bridge must use ordered broadcast, not `startActivityForResult` → bridge round-trip test in Task 1.
- Privileged command lifetime: Wi‑Fi/BT/brightness/volume/touch injection must restore on disconnect → daemon tests in Task 2.
- Missing/old Dash: Game Space must show a clear basic mode, not fake values → negotiation test in Task 3.
- DEX budget: every Java change must be followed by a local D8 size check → Task 1 gate.
- Backup isolation: Game Space and Dash exports must not overwrite each other → Task 8 JSON test.

---

### Task 1: Protected bridge in Dash Essential

**Files:**
- Modify: `android/package/AndroidManifest.xml`
- Modify: `android/platform/io/github/neeschal/dashessential/DashActivity.java`
- Modify: `runtime/host-rust/src/platform_bridge.rs`
- Modify: `runtime/host-rust/src/backend_bridge.rs`
- Test: `runtime/host-rust/src/backend_bridge.rs` unit tests

**Interfaces:**
- Produces: ordered-broadcast action `io.github.neeschal.dashessential.GAME_SPACE_BRIDGE`, guarded by `io.github.neeschal.dashessential.permission.BIND_GAME_SPACE`.
- Produces: `nativeGameSpaceCommand(String) -> String` on `DashActivity`.
- Produces: `dash_game_space_command(input_ptr, len, out_ptr, cap) -> i32` FFI, backed by `game_space_command(&str) -> serde_json::Value`.

- [ ] **Step 1: Write failing host tests for the allowlist**

Add tests asserting a helper `game_space_command` accepts `GET app.capabilities` and `GET app.fps.light`, rejects `ACTION import.apply` without the confirmation flag, and returns JSON with `ok:false` for an unknown command.

- [ ] **Step 2: Run them and watch them fail**

Run: `cargo check -p dash-essential-host --all-targets`
Expected: compile error on missing helper.

- [ ] **Step 3: Implement the host command helper and FFI**

In `backend_bridge.rs`, implement `game_space_command(cmd: &str) -> Value`: parse bounded UTF-8, check an explicit allowlist, call the existing `request`, and return `{"ok":true,"result":...}` or `{"ok":false,"error":...}`. Add `dash_game_space_command` FFI beside the other C exports, using the existing buffer contract. Add the JNI function in `platform_bridge.rs` that reads the Java UTF string and returns a `jstring`.

- [ ] **Step 4: Add the manifest permission and nested receiver**

Declare the signature permission and receiver action on `DashActivity`. Add a static nested `BroadcastReceiver` in `DashActivity` that checks the command extra length, calls `nativeGameSpaceCommand`, and sets result data. Never log payloads.

- [ ] **Step 5: Verify DEX and local gates**

Compile all `android/platform/**/*.java` with `javac --release 8`, run D8, assert `classes.dex ≤ 40960`. Run `cargo fmt --check` and `cargo check -p dash-essential-host --all-targets`.

- [ ] **Step 6: Commit**

```bash
git add android/package/AndroidManifest.xml android/platform/io/github/neeschal/dashessential/DashActivity.java runtime/host-rust/src/platform_bridge.rs runtime/host-rust/src/backend_bridge.rs
git commit -m "feat(bridge): add protected Game Space command bridge"
```

---

### Task 2: Privileged daemon commands

**Files:**
- Modify: `runtime/daemon-rust/src/lib.rs`
- Modify: `runtime/daemon-rust/src/app_runtime.rs`
- Test: `runtime/daemon-rust/src/lib.rs` unit tests

**Interfaces:**
- Produces: `SET system.wifi <0|1>`, `SET system.bt <0|1>`, `SET display.brightness <0..255>`, `SET audio.volume <stream> <level>`, `ACTION input.inject <json>`.
- Produces: session registry that releases Wi‑Fi/BT/brightness/volume overrides and touch injection when the bridge client disconnects.

- [ ] **Step 1: Write failing tests for bounds and restore**

Add tests that reject out-of-range brightness/volume, reject malformed `ACTION input.inject`, and assert a released session restores stored values from a fake command sink.

- [ ] **Step 2: Run daemon tests and watch them fail**

Run: `cargo test -p dash-essential-daemon --lib`
Expected: FAIL on the new assertions.

- [ ] **Step 3: Implement command handlers**

Add handlers in `app_runtime::command` before the runtime lock. Use existing helpers for `svc`/`settings` calls where present; add small wrappers otherwise. Touch injection is bounded to one payload, one foreground package, and explicit arm/release; never persists across a foreground change.

- [ ] **Step 4: Run daemon gates**

Run daemon tests, `cargo fmt --check`, `cargo clippy -p dash-essential-daemon -- -D warnings`.

- [ ] **Step 5: Commit**

```bash
git add runtime/daemon-rust/src/lib.rs runtime/daemon-rust/src/app_runtime.rs
git commit -m "feat(daemon): add bounded privileged Game Space commands"
```

---

### Task 3: Game Space app skeleton and bridge client

**Files:**
- Create: `game-space/pubspec.yaml`
- Create: `game-space/lib/main.dart`
- Create: `game-space/lib/bridge/dash_bridge.dart`
- Create: `game-space/android/app/src/main/AndroidManifest.xml`
- Create: `game-space/android/app/src/main/java/com/nrsqxw/dashgamespace/BridgeChannel.kt`
- Test: `game-space/test/dash_bridge_test.dart`

**Interfaces:**
- Consumes: ordered broadcast action from Task 1.
- Produces: `DashBridge.send(String command) -> Future<BridgeResult>`, where `BridgeResult` has `ok`, `result`, `error`.
- Produces: `DashBridge.capabilities() -> Future<Set<String>>`.

- [ ] **Step 1: Write failing Dart tests**

Test result JSON parsing for success, failure, and an empty/absent Dash response. Assert `capabilities()` returns an empty set when the bridge answers with `{}`.

- [ ] **Step 2: Run test and watch it fail**

Run: `cd game-space && flutter test test/dash_bridge_test.dart`
Expected: FAIL; Flutter is unavailable locally, CI will run it.

- [ ] **Step 3: Create the Flutter project and bridge channel**

Standard Flutter app, package `com.nrsqxw.dashgamespace`, minSdk 31. `BridgeChannel.kt` implements `sendOrderedBroadcast`, waits on a `BroadcastReceiver` result, and returns the JSON string to Dart. Add a 3-second timeout and a clear `DashUnavailable` result.

- [ ] **Step 4: Implement basic mode**

`main.dart` calls `capabilities()` on boot. With no bridge, show a labelled local-only shell; every Dash-backed tile is disabled with an explanation.

- [ ] **Step 5: Commit**

```bash
git add game-space
git commit -m "feat(game-space: add app skeleton and Dash bridge client"
```

---

### Task 4: Visual system and navigation

**Files:**
- Create: `game-space/lib/theme.dart`
- Create: `game-space/lib/widgets/glass_card.dart`
- Create: `game-space/lib/widgets/nav_capsule.dart`
- Create: `game-space/lib/screens/home_screen.dart`
- Test: `game-space/test/home_layout_test.dart`

**Interfaces:**
- Consumes: `BridgeResult` from Task 3 for live status card.
- Produces: `GameSpaceTheme` with dark/light/AMOLED schemes, glass card style, and four-column adaptive home layout.

- [ ] **Step 1: Write failing widget tests**

Assert four cards fit a 1080dp-wide surface, a narrow surface scrolls the row, and Explore/Handheld/Gamepad modes expose distinct nav labels.

- [ ] **Step 2: Run tests and watch them fail**

Run: `cd game-space && flutter test test/home_layout_test.dart`
Expected: FAIL before implementation; CI-only locally.

- [ ] **Step 3: Implement theme, cards, capsule, and mode switch**

Material 3 expressive palette, translucent gradient cards with a lighter top edge, blurred backdrop, shape-morphing capsule, three modes with distinct transition curves. Use only Flutter SDK widgets.

- [ ] **Step 4: Commit**

```bash
git add game-space/lib game-space/test/home_layout_test.dart
git commit -m "feat(game-space): build expressive home and navigation"
```

---

### Task 5: Games, profiles, and tune pages

**Files:**
- Create: `game-space/lib/data/game_library.dart`
- Create: `game-space/lib/data/profile.dart`
- Create: `game-space/lib/screens/games_screen.dart`
- Create: `game-space/lib/screens/profile_screen.dart`
- Create: `game-space/lib/screens/tune_screen.dart`
- Test: `game-space/test/profile_test.dart`

**Interfaces:**
- Consumes: `DashBridge` commands from Task 3.
- Produces: `GameProfile` JSON matching Dash's `SET app.profile <pkg> <json>` payload.

- [ ] **Step 1: Write failing JSON tests**

Test round-trip of a profile, default profile fallback, and rejection of unknown keys.

- [ ] **Step 2: Run tests and watch them fail**

CI-only: `cd game-space && flutter test test/profile_test.dart`.

- [ ] **Step 3: Implement library and profile pages**

Add games from `GET app.list`, launch via Android channel, per-game and default profiles, grouped tune rows backed by bridge commands. Unsupported capabilities stay disabled with an explanation.

- [ ] **Step 4: Commit**

```bash
git add game-space
git commit -m "feat(game-space): add game library, profiles and tune pages"
```

---

### Task 6: Overlays and widgets

**Files:**
- Create: `game-space/lib/overlays/game_bar.dart`
- Create: `game-space/lib/overlays/quick_settings.dart`
- Create: `game-space/lib/screens/widgets_screen.dart`
- Modify: `game-space/android/app/src/main/AndroidManifest.xml`
- Test: `game-space/test/widget_layout_test.dart`

**Interfaces:**
- Consumes: `GET app.fps.light` and overlay arming commands via bridge.
- Produces: draggable game bar, quick-settings panel, widget library with twelve groups.

- [ ] **Step 1: Write failing widget tests**

Assert unavailable readings render as "unavailable", never zero, and the widget list has the twelve specified groups.

- [ ] **Step 2: Run tests and watch them fail**

CI-only widget test command.

- [ ] **Step 3: Implement overlays**

Foreground services with `SYSTEM_ALERT_WINDOW`, explicit opt-in, and drag persistence. Game bar hosts Dash-backed widgets; FPS chip is armed through Dash, not duplicated.

- [ ] **Step 4: Verify Android compile in CI**

Standard Flutter build; no DEX cap applies to Game Space.

- [ ] **Step 5: Commit**

```bash
git add game-space
git commit -m "feat(game-space): add game bar and widget overlays"
```

---

### Task 7: Media, capture, and input tools

**Files:**
- Create: `game-space/lib/media/music_controller.dart`
- Create: `game-space/lib/media/capture_controller.dart`
- Create: `game-space/lib/input/crosshair.dart`
- Create: `game-space/lib/input/macro_panel.dart`
- Test: `game-space/test/media_state_test.dart`

**Interfaces:**
- Consumes: `ACTION input.inject` from Task 2 for opt-in macro/crosshair sessions.
- Produces: local music playlist with floating dot, MediaProjection capture, crosshair/gyro/macro panels.

- [ ] **Step 1: Write failing tests**

Test playlist persistence and that a macro session cannot start without an explicit arm and a foreground package.

- [ ] **Step 2: Run tests and watch them fail**

CI-only: `cd game-space && flutter test test/media_state_test.dart`.

- [ ] **Step 3: Implement controllers and platform channels**

Use MediaSession, MediaProjection, and the bounded bridge command. All privileged tools show a session banner and auto-release on foreground change.

- [ ] **Step 4: Commit**

```bash
git add game-space
git commit -m "feat(game-space): add music, capture and input tools"
```

---

### Task 8: Settings, backup, search, gamepad, and release shell

**Files:**
- Create: `game-space/lib/screens/settings_screen.dart`
- Create: `game-space/lib/screens/about_screen.dart`
- Create: `game-space/lib/data/backup.dart`
- Create: `game-space/lib/screens/gamepad_screen.dart`
- Create: `game-space/lib/search.dart`
- Test: `game-space/test/backup_test.dart`

**Interfaces:**
- Consumes: `GET save.bundle` and `ACTION import.apply` from bridge with in-Dash confirmation.
- Produces: independent Game Space backup file, search, gamepad mode, settings, bundled changelog.

- [ ] **Step 1: Write failing backup tests**

Assert Game Space JSON and Dash `save.bundle` exports are separate, and that an import requires an explicit confirm token.

- [ ] **Step 2: Run tests and watch them fail**

CI-only: `cd game-space && flutter test test/backup_test.dart`.

- [ ] **Step 3: Implement screens and backup**

InputManager gamepad listener, search filters, settings groups, appearance, per-app preferences, backup/import with confirmation, and a bundled changelog viewer.

- [ ] **Step 4: Commit**

```bash
git add game-space
git commit -m "feat(game-space): add settings, backup, search and gamepad mode"
```

---

### Task 9: Verification and handoff

**Files:** none (verification only)

- [ ] **Step 1: Run local gates in Dash repo**

```bash
cargo fmt --check
cargo test -p dash-essential-daemon
cargo clippy -p dash-essential-daemon -- -D warnings
./tools/test-release-sync.sh
./tools/test-root-module-contract.sh
```

- [ ] **Step 2: Verify DEX and CI**

Run the local `javac` + D8 size check for Dash platform DEX. Push and run the module workflow; confirm Flutter tests, module build and Platform DEX invariant all pass.

- [ ] **Step 3: Game Space build**

Build `game-space` APK in CI. Do not tag or release Game Space until the owner asks.

- [ ] **Step 4: Report**

Report local results, CI results, and any feature left blocked by device-only validation.

## Self-review

- Spec coverage: bridge (Task 1), privileged commands (Task 2), basic mode (Task 3), visual system (Task 4), profiles (Task 5), overlays/widgets (Task 6), media/input tools (Task 7), settings/backup/gamepad (Task 8), verification (Task 9).
- Review focus: all six failure modes have an owning task test or explicit gate.
- Type consistency: `BridgeResult`, `GameProfile`, `DashBridge.capabilities()` are used consistently.
- Proportion: the spec is broad by owner decision; tasks are kept to interfaces and tests rather than full widget code.
