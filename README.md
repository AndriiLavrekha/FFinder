# FFinder

FFinder is an independent, open-source Windows file indexing and search project. The goal is fast local filename and path search through a privileged indexing service, unprivileged GUI/CLI clients, crash-safe snapshots, and documented public Windows APIs.

FFinder is not affiliated with, endorsed by, or sponsored by Voidtools, Everything, Microsoft, or any other file-search product vendor.

## Current Status

Status: pre-alpha implementation workspace.

The repository contains the Rust workspace, CLI, GUI MVP, IPC/service-core contracts, NTFS/USN foundations, folder fallback foundations, and a repeatable portable release packaging path. Production Windows service installation and MSI packaging are not implemented yet.

## MVP Direction

- Windows-first.
- NTFS-first.
- Filename/path search only.
- Local machine only.
- Rust core, service, CLI, and GUI.
- `egui`/`eframe` for the MVP GUI.
- Named-pipe IPC between service and clients.
- Explicit local system-wide metadata mode with user warnings.
- No content indexing, remote API, AI, public plugin SDK, or enterprise ACL-aware claims in MVP.

## Repository Layout

- `docs/` - product, architecture, roadmap, security, testing, and Phase 0 decision docs.
- `crates/core-model/` - foundational identity/model types.
- `crates/winfs-usn/` - safe NTFS USN parser/path scaffolding for the Phase 01 proof of concept.
- `crates/ffinder-app/` - the single unified `ffinder.exe` binary: role dispatch (service/tray/gui/admin/CLI), tray shell, single-instance guard, startup registration.
- `crates/ffinder-cli/` - scriptable CLI client library and Phase 01 scan proof of concept.
- `crates/ffinder-gui/` - egui/eframe GUI library over IPC (hosted by the unified binary).
- `crates/ffinder-service-host/` - background service role: autonomous watcher/reconciliation runtime, SCM lifecycle, admin planning.
- `crates/folder-index/` - folder fallback scanner/model foundation.
- `crates/user-profile/` - local user-profile data boundary for optional history, bookmarks, saved filters, and file-list export/import.
- `crates/v1-regression/` - deterministic local V1 regression gate scaffold.
- `crates/v2-advanced/` - Phase 11 capability/threat-model/opt-in gate foundation.
- `.github/workflows/` - CI baseline.
- `installer/` - WiX v5 sources for the per-machine MSI installer.
- `scripts/package-release.ps1` - portable ZIP + MSI release packaging script.
- `LICENSE*`, `NOTICE` - licensing and attribution.

## Build From Source

Prerequisites:

- Rust stable toolchain.
- Windows is the target platform for real implementation work.

Commands:

```powershell
.\scripts\verify-rust.ps1
```

Equivalent individual commands:

```powershell
rustup run stable cargo fmt --all -- --check
rustup run stable cargo clippy --workspace --all-targets -- -D warnings
rustup run stable cargo test --workspace
cargo run -p ffinder-cli
```

On Windows machines where PATH resolves non-rustup Rust or MinGW tools first, use `scripts/verify-rust.ps1`; it pins rustup stable `RUSTC` and `RUSTDOC` and writes build artifacts under `target/stable-msvc`.

## Portable Preview Package

Build a local portable ZIP preview:

```powershell
.\scripts\test-release-packaging.ps1
.\scripts\package-release.ps1 -Version 0.4.0-preview -NoMsi
```

Artifacts are written under `artifacts/release/`:

- `FFinder-<version>-windows-x64.zip`
- `SHA256SUMS.txt`
- `RELEASE-METADATA.txt`

Current packages are unsigned portable previews. MSI installer output is not built yet because the repository does not have a production Windows service executable or installer project.

## Project Decisions

Read these before implementing:

- `docs/12_phase_0_review.md`
- `docs/13_decision_log.md`
- `docs/14_open_questions.md`
- `docs/15_release_distribution.md`
- `docs/16_unsafe_code_policy.md`
- `docs/17_clean_room_policy.md`

## License

FFinder is dual-licensed under MIT or Apache-2.0, at your option.
