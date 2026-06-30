# FFinder

FFinder is an independent, open-source Windows file indexing and search project. The goal is fast local filename and path search through a privileged indexing service, unprivileged GUI/CLI clients, crash-safe snapshots, and documented public Windows APIs.

FFinder is not affiliated with, endorsed by, or sponsored by Voidtools, Everything, Microsoft, or any other file-search product vendor.

## Current Status

Status: Phase 0 project shell and architecture baseline.

The repository currently contains design docs, governance files, and a minimal Rust workspace. NTFS indexing, the service, IPC, GUI, and release packaging are not implemented yet.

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
- `crates/ffinder-cli/` - placeholder CLI entry point.
- `.github/workflows/` - CI baseline.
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
