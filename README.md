# FFinder

FFinder is an independent, open-source Windows file search project. A background process indexes folders selected by the current Windows user.

FFinder is not affiliated with, endorsed by, or sponsored by Voidtools, Everything, Microsoft, or any other file-search product vendor.

## Current Status

Status: early preview. Expect bugs, and read the [known limitations](docs/26_known_limitations.md).

Install the MSI, or extract the ZIP and open `bin\ffinder.exe` to start search and the FFinder notification-area icon without elevation. On first launch, review the selected fixed drives, optional removable drives, extra folders and exclusions. Choose **Start indexing** to confirm. Existing profiles keep their current locations. Closing the window keeps FFinder running in the tray. Right-click the blue folder and magnifier for Diagnostics, service controls and **Exit FFinder**, which also stops the background service. Windows may put the icon under **Show hidden icons**.

Leave the search box empty to browse files sorted by full path. Select a column heading to sort by it instead. The list starts with 100 files and loads more as you scroll. Type to filter and clear the box to return to the list.

Use **Settings → Reindex** to rescan all saved locations and remove outdated results.

## Install

Download the MSI from [Releases](https://github.com/AndriiLavrekha/FFinder/releases/latest). It installs for your Windows account without administrator rights. The program is not signed with a Windows certificate yet, so Windows may show a warning. Compare the file with `SHA256SUMS.txt`, or check its signature with [minisign](https://jedisct1.github.io/minisign/) and [the update key](assets/update-key.pub). A portable ZIP is also available.

FFinder can check for new versions and install them. Both are off until you turn them on.

## Faster restarts

FFinder saves a separate search index per folder under the standard Windows user profile. Cached results are provisional while live scans check for changes. Choose **Settings → Index cache → Disable and clear** to keep search in memory only, or **Clear cache** to discard saved indexes without turning caching off. See [the user guide](docs/21_user_guide.md).

## MVP Direction

- Windows-first.
- NTFS-first.
- Filename/path search only.
- Local machine only.
- Rust core, service, CLI, and GUI.
- `egui`/`eframe` for the MVP GUI.
- Named-pipe IPC between service and clients.
- A private named pipe and folder configuration for each Windows account.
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
- `installer/` - WiX v5 per-user MSI.
- `scripts/package-release.ps1` builds the portable ZIP, and the MSI with `-ReleaseMsi`.
- `LICENSE*`, `NOTICE` - licensing and attribution.

## Build From Source

Prerequisites:

- Rust stable with the MSVC toolchain and a Windows SDK containing the resource compiler. The `winresource` build dependency embeds the multi-size FFinder icon in the executable.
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

The program has no Windows code signature. Verify its checksum before running it.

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
