# Overlay heat follow-up Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Cut the 1.23.17 overlay's new per-tick work, polish the app picker, and sweep for bugs without changing existing `GET app.fps` consumers.

**Architecture:** Rust daemon gains `GET app.fps.light` backed by a four-sensor telemetry sample; the host bridge requests it with a fallback to the full snapshot. Java slows its tick while the chip is hidden. Dart adds a Clear action to the picker. Version bump and release are out of scope.

**Tech Stack:** Rust (daemon, host FFI), Java (platform service), Dart (settings UI).

**Spec:** `docs/superpowers/specs/2026-11-24-overlay-heat-followup-design.md`

## Global Constraints

- Platform DEX stays ≤ 40,960 bytes (`tools/compile-platform-bridge.sh`).
- No new dependencies, permissions, or Java classes.
- `GET app.fps` keys and behavior stay unchanged.
- Flutter SDK is unavailable locally; Dart tests run in CI.
- Local Rust gates: `cargo fmt --check`, `cargo clippy -p dash-essential-daemon -- -D warnings`, `cargo test -p dash-essential-daemon`.
- Known unrelated daemon test failure: `app_runtime::tests::a_conditional_profile_takes_over_when_no_app_is_in_front` (device-only, Permission denied on touch node).

## Review Focus

- Hidden overlay must not keep doing 2 Hz IPC → Java backoff test/inspection.
- Older daemon without `GET app.fps.light` must still render → host fallback.
- Light snapshot must omit unavailable sensors, not print fake zeros → Rust payload test.
- Clear action must not disable auto-show or drop other settings → Dart config test.
- DEX cap must not regress → local D8 size check before commit.

---

### Task 1: Light snapshot in the daemon

**Files:**
- Modify: `runtime/daemon-rust/src/telemetry.rs`
- Modify: `runtime/daemon-rust/src/foreground_fps.rs`
- Modify: `runtime/daemon-rust/src/app_runtime.rs`
- Test: `runtime/daemon-rust/src/foreground_fps.rs` (unit tests)

**Interfaces:**
- Produces: `telemetry::light_sample() -> Telemetry` with only `cpu_load`, `ram_used_mb`, `ram_total_mb`, `battery_level` populated.
- Produces: `foreground_fps::overlay_json_light() -> serde_json::Value`.
- Produces: daemon command `GET app.fps.light`, accepted by `app_runtime::is_command` and handled before the runtime lock.

- [ ] **Step 1: Write failing tests in `foreground_fps.rs`**

```rust
#[test]
fn the_light_overlay_carries_only_the_chip_fields() {
    let telemetry = Telemetry {
        cpu_load: 42,
        ram_used_mb: 6144,
        ram_total_mb: 12288,
        battery_level: 85,
        gpu_mhz: 890,
        ..Default::default()
    };
    let value = overlay_json_with(&FpsReading::unavailable(), Some("com.game"), telemetry);
    assert_eq!(value["cpuLoad"], 42);
    assert_eq!(value["batteryLevel"], 85);
    assert!(value.get("gpuMHz").is_none());
}
```

Also assert `is_command("GET app.fps.light")` is true in `app_runtime.rs` tests.

- [ ] **Step 2: Run the tests and watch them fail**

Run: `cargo test -p dash-essential-daemon --lib`
Expected: FAIL on the new assertions or compile error on missing function.

- [ ] **Step 3: Implement `light_sample` and `overlay_json_light`**

`light_sample()` reads `/proc/stat` via `update_cpu_load()`, `/proc/meminfo` via `memory()`, and battery capacity via `battery_number("capacity")`. Build a `Telemetry` with only those four fields set; leave the rest `Default`. Reuse `overlay_json_with` for key emission.

- [ ] **Step 4: Wire `GET app.fps.light` in `app_runtime.rs`**

Add the command to `is_command` and route it to `foreground_fps::overlay_json_light()` beside the existing `GET app.fps` early return.

- [ ] **Step 5: Run tests, fmt, clippy**

Run the Step 2 command, then `cargo fmt --check` and `cargo clippy -p dash-essential-daemon -- -D warnings`. Expected: new tests pass; gates clean.

- [ ] **Step 6: Commit**

```bash
git add runtime/daemon-rust/src/telemetry.rs runtime/daemon-rust/src/foreground_fps.rs runtime/daemon-rust/src/app_runtime.rs
git commit -m "feat(daemon): add a light overlay snapshot"
```

---

### Task 2: Host bridge uses the light snapshot with fallback

**Files:**
- Modify: `runtime/host-rust/src/backend_bridge.rs`
- Modify: `runtime/host-rust/src/platform_bridge.rs`
- Test: existing host bridge tests, plus one new test for the fallback helper

**Interfaces:**
- Consumes: `GET app.fps.light` from Task 1.
- Produces: `foreground_fps_light_json() -> String` used by `FpsOverlayService_nativeSnapshot`.

- [ ] **Step 1: Write a failing test for the fallback**

Add a host test that a light request returning an error yields the same string as the current `foreground_fps_json()` fallback (`"{}"`). Use the project's existing request-injection seam if one exists; otherwise test the pure fallback helper.

- [ ] **Step 2: Run the test and watch it fail**

Run: `cargo test -p dash-essential-host --lib`
Expected: FAIL on the missing helper.

- [ ] **Step 3: Implement the helper**

`foreground_fps_light_json()` requests `GET app.fps.light`; on any error it requests `GET app.fps`, then falls back to `"{}"`. Point `Java_..._FpsOverlayService_nativeSnapshot` at it. Add `GET app.fps.light` to the host command allowlist.

- [ ] **Step 4: Run tests and gates**

Run `cargo test -p dash-essential-host --lib`, `cargo fmt --check`, `cargo clippy -p dash-essential-host --all-targets -- -D warnings`. Expected: pass.

- [ ] **Step 5: Commit**

```bash
git add runtime/host-rust/src/backend_bridge.rs runtime/host-rust/src/platform_bridge.rs
git commit -m "feat(host): use the light overlay snapshot"
```

---

### Task 3: Back off the hidden overlay tick

**Files:**
- Modify: `android/platform/io/github/neeschal/dashessential/FpsOverlayService.java`

**Interfaces:**
- Consumes: `attached` field after the sample tick.
- Produces: no new methods, no new classes.

- [ ] **Step 1: Change the reschedule interval**

In the `sample` runnable, replace the fixed `postDelayed(this, 500)` with `postDelayed(this, attached ? 500 : 2000)`. Keep the existing `main.post` gate unchanged.

- [ ] **Step 2: Verify Java compiles and DEX stays under cap**

Run `javac --release 8` on all `android/platform/**/*.java` with a local `android.jar`, then D8 and `wc -c classes.dex`. Expected: compile succeeds; DEX ≤ 40,960 bytes. If over cap, remove other bytes before continuing.

- [ ] **Step 3: Commit**

```bash
git add android/platform/io/github/neeschal/dashessential/FpsOverlayService.java
git commit -m "perf(overlay): back off the hidden tick"
```

---

### Task 4: Clear action in the app picker

**Files:**
- Modify: `ui/flutter/lib/main.dart` (`_pickFpsOverlayApps`)
- Test: `ui/flutter/test/fps_overlay_auto_test.dart`

**Interfaces:**
- Consumes: existing `selected` set in the picker.
- Produces: no new settings keys.

- [ ] **Step 1: Add a failing Dart test**

Extend `fps_overlay_auto_test.dart` with a test that `copyWith(fpsOverlayAutoPackages: const <String>[])` clears the list without changing `fpsOverlayAutoOnly`.

- [ ] **Step 2: Run the test (CI only) and watch it fail**

Run `flutter test test/fps_overlay_auto_test.dart` in an environment with Flutter. Expected: FAIL before implementation. Locally record that Flutter is unavailable.

- [ ] **Step 3: Implement the Clear action**

Add a `TextButton` labelled `Clear` beside `Cancel` in the dialog actions. Its handler clears `selected` via `setDialogState` only; Save still commits. Keep Save sorting the list.

- [ ] **Step 4: Add the test to CI if missing**

The test file is already in the CI list from 1.23.17. Verify it stays there.

- [ ] **Step 5: Commit**

```bash
git add ui/flutter/lib/main.dart ui/flutter/test/fps_overlay_auto_test.dart
git commit -m "feat(ui): let the overlay app picker clear its selection"
```

---

### Task 5: Bug sweep and final gates

**Files:** none (verification only)

- [ ] **Step 1: Run local gates**

```bash
cargo fmt --check
cargo test -p dash-essential-daemon
cargo clippy -p dash-essential-daemon -- -D warnings
./tools/test-release-sync.sh
./tools/test-root-module-contract.sh
```

Expected: all pass except the known device-only touch-node test.

- [ ] **Step 2: Check for regressions**

Run a grep for stale hallucinated identifiers and review `git diff v1.23.17-dash...HEAD` for accidental edits.

- [ ] **Step 3: Commit any final fix and report**

No push or release. Report local results and the exact steps the reporter should take to verify heat after flashing.
