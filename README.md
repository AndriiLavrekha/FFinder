<img src="https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/assets/ffinder.svg" width="112" alt="FFinder logo">

# FFinder

FFinder is an independent, open-source Windows file search project. A background process indexes folders selected by the current Windows user.

FFinder is not affiliated with, endorsed by, or sponsored by Voidtools, Everything, Microsoft, or any other file-search product vendor.

## Install

Open PowerShell on 64-bit Windows and run:

```powershell
irm https://raw.githubusercontent.com/AndriiLavrekha/FFinder/main/scripts/install.ps1 | iex
```

This installs the latest release for your Windows account and opens the search window. No administrator rights are needed. Choose your drives in the window and select **Start indexing**. Run the same command again to update. Updates keep your startup choice.

The script sets FFinder to run in the background when you sign in. To see search after a restart, go to **Settings → Startup at Windows sign-in** and choose **Open the search window**. Choose **Off** to start FFinder manually. This setting applies only to your Windows account.

FFinder only sees files your account can access. Uninstall it in **Windows Settings > Apps > Installed apps**.

[The script](scripts/install.ps1) compares the download with the release's `SHA256SUMS.txt`. That catches a damaged download, but does not prove who published it. The program is not signed with a Windows certificate yet.

To install by hand, download the MSI from [Releases](https://github.com/AndriiLavrekha/FFinder/releases/latest). Windows may show a warning. Check its signature with [minisign](https://jedisct1.github.io/minisign/) and [the update key](assets/update-key.pub). This way, FFinder does not start at sign-in unless you turn it on. A portable ZIP is also available.

FFinder can check for new versions and install them. Both are off until you turn them on.

## Current Status

Status: early preview. Expect bugs, and read the [known limitations](docs/26_known_limitations.md).

Install the MSI, or extract the ZIP and open `bin\ffinder.exe` to start search and the FFinder notification-area icon without elevation. On first launch, review the selected fixed drives, optional removable drives, extra folders and exclusions. Choose **Start indexing** to confirm. Existing profiles keep their current locations. Closing the window keeps FFinder running in the tray. Right-click the blue magnifier with an F for **Index status**, service controls and **Exit FFinder**, which also stops the background service. Windows may put the icon under **Show hidden icons**.

Leave the search box empty to browse files sorted by full path. Select a column heading to sort by it instead. The list starts with 100 files and loads more as you scroll. Type to search: the best match comes first, and **Enter** goes to it. Clear the box to return to the list. Press **Ctrl+Alt+F** in any program to open or hide FFinder, or choose other keys in **Settings → Keyboard shortcut**. The buttons under the search box show only folders, documents, pictures and other types. The **?** button lists search examples and keyboard shortcuts. Double-click a result to open it, or right-click it for more actions. Colors follow the light or dark mode of Windows.

Right-click a result, or select several, to copy the files, drag them to another program or move them to the Recycle Bin. **Space** previews pictures and text. The pie chart button shows what fills your drives, as bars or as a map of rectangles, and finds duplicate files. If nothing matches, FFinder corrects a small typo, and it understands words such as `last week` and `big`. See [the user guide](docs/21_user_guide.md).

## New in 0.8.0

- Press **Ctrl+K** or open **Tools** to rename, move, copy, compare, tag, pack or convert the selected results. FFinder shows every change first and never overwrites a file.
- Collect files from several tabs on the **File shelf**. Find out which program keeps a file open.
- **Search file contents…** reads the files you choose, only after you select **Start**.
- **Disk space** suggests files to clean up and groups similar photos. You choose what goes to the Recycle Bin.
- Optional and off by default: a compact launcher, and read-only access for AI clients with `ffinder mcp`.

See the [0.8.0 release notes](docs/0.8.0.md) for limits. Earlier: [0.7.0](docs/0.7.0.md).

## Faster restarts

FFinder saves a separate search index per folder under the standard Windows user profile. Cached results are provisional while live scans check for changes. Choose **Settings → Faster start → Disable and clear** to keep search in memory only, or **Clear saved files** to discard saved indexes without turning caching off. See [the user guide](docs/21_user_guide.md).

## MVP Direction

- Windows-first.
- NTFS-first.
- The index holds filenames and paths only.
- Local machine only.
- Rust core, service, CLI, and GUI.
- `egui`/`eframe` for the MVP GUI.
- Named-pipe IPC between service and clients.
- A private named pipe and folder configuration for each Windows account.
- File contents are read only for a preview or a tool that you start, or by an AI client that you allowed with `--allow-content`. They are never added to the index.
- No content indexing, remote API, AI, public plugin SDK, or enterprise ACL-aware claims in MVP.

## Repository Layout

- `docs/` - product, architecture, roadmap, security, testing, and Phase 0 decision docs.
- `crates/core-model/` - foundational identity/model types.
- `crates/winfs-usn/` - safe NTFS USN parser/path scaffolding for the Phase 01 proof of concept.
- `crates/ffinder-app/` - the single unified `ffinder.exe` binary: role dispatch (service/tray/gui/admin/mcp/CLI), tray shell, single-instance guard, startup registration.
- `crates/ffinder-api/`, `crates/ffinder-mcp/` - read-only local API and the stdio MCP server behind `ffinder mcp`.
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
