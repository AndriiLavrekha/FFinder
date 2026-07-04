# Phase 05 Live Replay Daemon Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Finish Phase 05 by adding a small daemon orchestration crate that runs live replay ticks, publishes durable replay/dirty outcomes, and exposes fresh or rebuild-required status through the existing IPC service state.

**Architecture:** Add `crates/daemon` as the only crate that composes `core-model`, `index-store`, `ipc`, and `winfs-usn`. Lower-level crates keep their current boundaries: `core-model` remains pure, `index-store` owns durable files, `ipc` owns protocol/status, and `winfs-usn` owns Windows API buffers.

**Tech Stack:** Rust workspace crate, dependency-free orchestration over existing project crates, TDD with `rtk powershell ... rustup run stable cargo test --target-dir target/stable-msvc`.

## Global Constraints

- Use TDD: write failing behavior tests before production code.
- Use `rtk` for shell commands.
- Use `scripts/verify-rust.ps1` for full verification because plain `cargo` can pick the wrong toolchain/linker.
- Do not add unsafe code outside `crates/winfs-usn`.
- Do not claim elevated Windows smoke coverage from the non-elevated controller shell.

---

### Task 1: Add Daemon Crate and Live Replay Tick

**Files:**
- Modify: `Cargo.toml`
- Create: `crates/daemon/Cargo.toml`
- Create: `crates/daemon/src/lib.rs`
- Create: `crates/daemon/tests/live_replay.rs`

**Interfaces:**
- Consumes: `SnapshotStore::publish_replayed_current_snapshot_generation`, `SnapshotStore::publish_dirty_volume_state_from_replay_outcome`, `plan_journal_replay_from_checkpoint`, `ServiceState::with_volume_statuses`.
- Produces: `LiveReplayVolume`, `LiveReplayTickOutcome`, `LiveReplayError`, `run_live_replay_tick`.

- [x] Write failing daemon tests for dirty journal mismatch and applied replay publication.
- [x] Run focused daemon tests and verify failure on missing crate/APIs.
- [x] Implement minimal daemon crate and live replay tick.
- [x] Run focused daemon tests and verify they pass.

### Task 2: Add Bounded Live Replay Loop and Stress Coverage

**Files:**
- Modify: `crates/daemon/src/lib.rs`
- Modify: `crates/daemon/tests/live_replay.rs`

**Interfaces:**
- Consumes: Task 1 `run_live_replay_tick`.
- Produces: `LiveReplayLoopLimits`, `LiveReplayLoopReport`, `run_live_replay_loop`.

- [x] Write failing tests for bounded multi-tick replay and zero-limit rejection.
- [x] Run focused daemon loop tests and verify expected failure.
- [x] Implement minimal bounded loop with no accumulated per-record history.
- [x] Run focused daemon tests and verify they pass.

### Task 3: Wire Phase 05 Documentation and Verification

**Files:**
- Modify: `docs/implementation-phases/05-journal-replay-and-live-updates.md`
- Modify: `project-progress/Progress.md`
- Modify: `project-progress/Tasks.md`
- Modify: `project-progress/Session Log.md`

**Interfaces:**
- Consumes: daemon crate verification evidence.
- Produces: updated Phase 05 completion state with remaining caveats limited to elevated/manual smoke.

- [x] Update docs to mark service-hosted live replay orchestration and stress coverage implemented.
- [x] Run focused `ffinder-daemon` tests.
- [x] Run `rtk git diff --check`.
- [x] Run full `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.
- [x] Commit and push verified Phase 05 daemon checkpoint.
