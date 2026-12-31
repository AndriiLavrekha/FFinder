# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project

FFinder is an independent, open-source Windows file indexing/search project (not affiliated with Voidtools/Everything/Microsoft). Rust, edition 2024, Windows-first, NTFS-first, local machine only. The index holds names and paths, never file contents. Public releases exist (early preview, per-user MSI and portable ZIP); see `project-progress/Progress.md` for the current one.

## Build, Test, Lint

Preferred (pins rustup stable `RUSTC`/`RUSTDOC`, avoids PATH conflicts with non-rustup Rust/MinGW, writes to `target/stable-msvc`):

```powershell
.\scripts\verify-rust.ps1
```

Equivalent individual commands:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p ffinder-cli
```

Single test / single crate:

```powershell
cargo test -p ffinder-query-engine parses_quoted_phrase_query
cargo test -p ffinder-daemon
```

Test naming convention: name by behavior, e.g. `parses_quoted_phrase_query`, `replays_rename_after_restart`.

Run `.\scripts\test-release-packaging.ps1` after changing packaging scripts, release docs, release workflows, issue templates, or the packaged file list. It builds a portable ZIP and an MSI and validates both (MSI row validation runs in a child process — see `scripts/inspect-msi-database.ps1` — so COM handles release and the file unlocks for cleanup).

Building a release package locally:

```powershell
.\scripts\package-release.ps1 -Version 0.8.0 -ReleaseMsi       # release ZIP + MSI (WiX v5 required)
.\scripts\package-release.ps1 -Version 0.8.0-preview -NoMsi  # ZIP only
```

Service-role smoke tests live in `scripts/test-scm-smoke.ps1` / `scripts/invoke-scm-smoke.ps1` (SCM install/start/stop/uninstall lifecycle); these mutate real Windows service state, so treat them as manual/CI-only, not routine dev-loop commands.

CI (`.github/workflows/ci.yml`) runs on `windows-latest`: fmt check, clippy `-D warnings`, `cargo test --workspace`, then installs WiX and runs `test-release-packaging.ps1`. Match this locally before pushing.

## Architecture

### Unified binary, role dispatch

There is one shipped executable, `ffinder.exe` (crate `ffinder-app`, see `crates/ffinder-app/src/main.rs`). `parse_role(&args)` picks an `AppRole` and dispatches to a different subsystem crate — the binary itself contains almost no logic:

- `AppRole::Service` → `ffinder_service_host::run_service_role` (background service: watcher/reconciliation runtime, SCM lifecycle, admin planning)
- `AppRole::Tray` (Windows-only) → `ffinder_app::tray_app::run_tray_app` (tray shell, single-instance guard, startup registration)
- `AppRole::Gui` → `ffinder_gui::run_gui_app` (egui/eframe GUI, talks to the service over IPC)
- `AppRole::Admin` → `ffinder_app::run_admin_command` (service install/uninstall/start/stop, startup enable/disable, shutdown-over-pipe)
- `AppRole::Mcp` → read-only stdio MCP server (`ffinder-mcp` over `ffinder-api`)
- `AppRole::Worker` → isolated `extract-worker` that parses documents, pictures and archives
- `AppRole::Cli` → `ffinder_cli::run` (scriptable CLI client)

When changing role-dispatch behavior, `crates/ffinder-app/src/main.rs` and `crates/ffinder-app/src/lib.rs` (role parsing) are the entry points to read first; the design is recorded in `docs/35_unified_app_shell.md`.

### Service/client privilege split

The core architectural boundary (see `docs/03_architecture_design.md`) is: a privileged indexer **service** owns volume enumeration, USN journal reading, folder scanning, and the persistent index; unprivileged **clients** (GUI, CLI, tray) never touch index files directly and only talk to the service over a named-pipe IPC protocol (`crates/ipc`) with protocol versioning, request size limits, cancellation IDs, paging, generation IDs, and structured errors. Preserve this boundary — don't let clients read index storage directly, and don't add unsafe Windows API calls outside the crates named below.

### Crate map

- `core-model` — foundational identity/model types (`FileKey`, `VolumeKey`, `ItemId`, normalized string model) shared by nearly everything.
- `winfs-usn` — safe NTFS USN journal parser/path scaffolding. Unsafe Windows filesystem API boundary; governed by `docs/adr/0001-windows-filesystem-api-boundary.md`.
- `folder-index` — folder-fallback scanner/model for non-USN paths.
- `index-store` — persistent index storage (snapshot manifest, WAL/update log).
- `query-engine` — query grammar/parser and evaluation over index snapshots (literals, quoted phrases, implicit AND, unary NOT, `ext:`/`path:`/`type:`/`size:`/`modified:`; bounded regex mode per `docs/30_bounded_regex_mode.md`).
- `daemon` — watcher/reconciliation runtime tying USN/folder sources into the index store. Unsafe Windows folder-watcher boundary; governed by `docs/adr/0003-windows-folder-watcher-boundary.md`.
- `ipc` — named-pipe protocol between service and clients.
- `ffinder-service-host` — SCM (Service Control Manager) lifecycle and admin planning for the service role. Unsafe SCM boundary; governed by `docs/adr/0002-windows-service-control-manager-boundary.md`.
- `ffinder-app` — the unified `ffinder.exe` binary: role dispatch, tray shell (`tray.rs`, `tray_app.rs`, `tray_shell.rs`), single-instance guard, startup registration (Run key).
- `ffinder-gui` — egui/eframe GUI library, hosted by the unified binary, talks to the service over `ipc`.
- `ffinder-cli` — scriptable CLI client library.
- `ffinder-api`, `ffinder-mcp` — read-only local API and the stdio MCP server behind `ffinder mcp` (ADR 0018).
- `user-profile` — local user-profile data boundary (history, bookmarks, saved filters, file-list import/export).
- `alpha-triage`, `v1-regression`, `v2-advanced` — gate/scaffolding crates for pre-alpha triage, deterministic V1 regression baselines, and V2 advanced-capability opt-in gating.

### Installer/release packaging

The WiX v5 fixture in installer/Package.wxs targets the current user only. The packaging script emits a portable ZIP by default. Use -SkipBuild -TestMsi only for local installer database checks.

## Unsafe code policy

Unsafe Rust is restricted to narrow boundaries, each governed by an ADR. `docs/16_unsafe_code_policy.md` has the full list. The main ones:

- `winfs-usn` (volume handles, USN journal queries) — ADR 0001
- `ffinder-service-host` (SCM adapter) — ADR 0002
- `daemon` (Windows folder watcher adapter) — ADR 0003
- `ipc` (named pipe ownership checks) — ADR 0006
- `ffinder-app` (tray, file actions, extraction worker) — ADRs 0005, 0012, 0013, 0015

Rules: new unsafe code needs an ADR first; it must stay out of application orchestration, GUI, and CLI code; every unsafe block needs a nearby safety comment; raw Windows structs must convert to project-owned safe types before crossing crate boundaries; buffer length/alignment/version/pointer validity must be checked before parsing; binary parsers need fuzz or fixture tests.

## Decision records and required reading

Read before implementing anything non-trivial:

- `docs/12_phase_0_review.md`, `docs/13_decision_log.md`, `docs/14_open_questions.md` — accepted decisions and open questions; MVP scope is intentionally narrow (no content indexing, remote API, AI features, public plugin SDK, or enterprise ACL-aware claims without a new ADR/decision record).
- `docs/03_architecture_design.md` — component diagram and workspace layout.
- `docs/35_unified_app_shell.md` — unified-binary role-dispatch design.
- `docs/15_release_distribution.md`, `docs/25_security_model.md`, `docs/26_known_limitations.md` — release and security posture.
- `docs/adr/` — architectural decisions affecting API contracts, persistence, security, release process, or dependency choices; use `docs/adr/0000-template.md` for new ones.

## Clean-room requirement

Do not copy proprietary names, icons, screenshots, UI assets, installer text, documentation wording, database formats, or private protocol behavior from other file-search products (Everything, Voidtools, etc.). Public Windows/Rust documentation and high-level feature categories are fine to reference; implementation, examples, docs, and assets must be original. See `docs/17_clean_room_policy.md`. Disclose (and expect rejection of) any contribution derived from reverse engineering or copied proprietary material.

## Progress tracking

This repo uses Awesome Progress Tracker. `project-progress/Progress.md` is the canonical resume source — read it before changing project files, and update it (Resume Snapshot, Next Action, Blockers) before finishing meaningful work.
