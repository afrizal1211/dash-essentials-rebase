# 1.23.17 follow-up: light overlay snapshot, idle backoff, settings polish — design

Date: 2026-11-24
Status: owner said "proceed"; questions waived.

## Intent

A 1.23.17 user reported the phone heats up. The reporter has not flashed this build yet (owner confirmed), so no device measurement exists. Scope of this work is evidence-based reduction of the new per-tick cost, plus settings polish and a bug sweep. No on-device heat claim.

## Evidence

- `FpsOverlayService.java:148` samples every 500 ms; each tick calls JNI `nativeSnapshot` → `GET app.fps`.
- New in 1.23.17: `foreground_fps::overlay_json()` calls `crate::telemetry::sample(None)`. That reads `/proc/stat`, `/proc/meminfo`, 8 CPU frequencies, 16 `scaling_max_freq` attempts, thermal zones, battery temp/capacity/current/voltage, GPU util/freq, device-tree max temp and `/proc/cpuinfo` — roughly 30+ sysfs reads per tick, on the IPC thread.
- The chip renders only 4 of those sensors: `cpuLoad`, `ramUsedMb`, `ramTotalMb`, `batteryLevel`.
- When auto-show is armed and no selected app is in front, the service still samples at 500 ms to decide to stay hidden.

## Goals

- Keep the chip output and all existing `GET app.fps` keys unchanged for other consumers.
- Add a light snapshot for the overlay path that reads only the chip's four sensors plus the frame reading.
- Slow the hidden tick so an armed-but-hidden overlay stops doing 2 Hz IPC.
- Small, useful settings polish: clear selected apps in one action.
- Bug sweep with local gates; keep the platform DEX ≤ 40,960 bytes.

## Non-goals

- No claim that heat is fixed on hardware; reporter must verify after flash.
- No new dependencies, permissions, or Java classes.
- No version bump, tag, or release until this work is verified and the owner asks.

## Approaches

1. Split telemetry into full and light samples (chosen). Full `GET app.fps` stays for diagnostics/FPS meter; new `GET app.fps.light` serves the Java overlay. Host bridge tries light first, falls back to full for older daemons. Keeps compatibility and removes the new cost at its source.
2. Cache all telemetry fields. Rejected: max GPU/CPU frequencies are user-controlled; caching would make recording stale.
3. Move the gate into native. Rejected: larger cross-layer change than the evidence supports.

## Builder calls

- Light payload keeps frame keys from `FpsReading` and the same `package` key; omits sensor keys absent from the light sample.
- Hidden tick uses 2000 ms; visible tick stays 500 ms.
- Picker clearance only edits the saved selection; it does not switch off auto-show.
