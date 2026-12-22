# Alpha Release Checklist

Status: Phase 09 release gate

Use this checklist before publishing any public alpha artifact.

## Build And Package

- [ ] Build on Windows with the repository Rust toolchain.
- [ ] Run `scripts/verify-rust.ps1`.
- [ ] Run `scripts/test-release-packaging.ps1`.
- [ ] Run `scripts/package-release.ps1 -Version <version> -NoMsi`.
- [ ] Confirm `FFinder-<version>-windows-x64.zip` exists.
- [ ] Verify `SHA256SUMS.txt` covers the ZIP and external metadata. Compare the extracted executable hash with `executable-sha256`.
- [ ] Confirm `RELEASE-METADATA.txt` reports the correct signing and MSI status. For a signed candidate verify Windows trust, timestamp and approved signer after extraction.

## Artifact Contents

- [ ] Verify `access=per-user` and confirm no installer is uploaded.
- [ ] `FFinder-<version>-windows-x64.zip` (portable), containing:
- [ ] `bin/ffinder.exe` (single unified binary; no other executables)
- [ ] `README.md`
- [ ] `LICENSE`
- [ ] `LICENSE-MIT`
- [ ] `LICENSE-APACHE`
- [ ] `NOTICE`
- [ ] `SECURITY.md`
- [ ] user guide
- [ ] admin guide
- [ ] troubleshooting guide
- [ ] security model
- [ ] known limitations
- [ ] release notes template

## Manual Smoke

- [ ] Extract portable ZIP on a clean Windows machine or VM.
- [ ] Verify the ZIP checksum.
- [ ] Run `bin\ffinder.exe status --output human`.
- [ ] Double-click `bin\ffinder.exe`. Check that one search window opens and one blue folder and magnifier appears in the notification area. Check quiet startup separately with `ffinder tray`.
- [ ] Check left-click restore, right-click Diagnostics, shutdown, restart, Exit tray, Explorer restart recovery and high-DPI rendering. Verify a tray relaunch reconnects to a live background process.
- [ ] Open the search window from the tray; close it; confirm the tray and service keep running and the window reopens from the tray.
- [ ] Create a file under a configured folder root; confirm it appears in search results.
- [ ] Use the tray's "Shut down server"; confirm the service stops and the HUD shows the disconnected banner.
- [ ] Confirm service-unavailable messaging is actionable when no service is running.
- [ ] Confirm the GUI explains same-account visibility.
- [ ] Confirm docs explain that portable mode does not install a service automatically and how `ffinder admin` configures startup.

## Account isolation

- [ ] On a clean VM, create two standard accounts. Start the extracted app as each user and index distinct synthetic folders.
- [ ] Verify independent search results, settings, shutdown and login startup.
- [ ] From the second account, confirm a connection to the first account's pipe is denied. Verify no roots or search results changed.
- [ ] Restart both applications, then repeat after sign-out and reboot.
- [ ] Confirm no machine service, shared root file or system PATH entry is created. Check a portable upgrade and rollback with settings preserved.
- [ ] Record the Windows version, build hash and results without collecting private paths.

## Installed release checks

The per-user MSI is a local database fixture. Keep it out of release uploads. Inspect the database using `scripts/test-release-packaging.ps1`. Run the following separately on a disposable Windows machine before distributing any installer.

- [ ] Install as a standard user. Confirm the Start menu opens setup, no machine service appears, no PATH or startup entry changes, and a second account does not inherit the installation.
- [ ] Configure two test folders with exclusions, a saved filter and a cache preference. Rebuild, close the tray and shut down the background host before upgrading.
- [ ] Test consecutive previews, preview to final, same-version maintenance, blocked downgrade and rollback after a failed upgrade. Verify settings and search after each step.
- [ ] Run the lifecycle test with distinct binaries and recovery enabled. Check the original installation survives a package lock, then verify the upgraded binary hash, startup command repair and profile preservation.
- [ ] Test upgrade and uninstall with a running tray and host. Check the prompts and verify there are no orphan processes.
- [ ] Test removal with login startup enabled. Verify no dangling startup entry remains. Check the optional LoginStartup feature, its FFinderInstalledTray value and the separate portable FFinderTray registration. Confirm that upgrading preserves the installed choice and uninstall leaves portable startup untouched.
- [ ] Verify removal of the application files, shortcut and installer markers while preserving the user profile and source files. Reinstall and check settings and search again.
- [ ] Verify signing and timestamps on the executable and completed installer. Record hashes and Windows build details.

## Live ReFS Smoke

Run only on a clean Windows machine or VM with an explicitly identified ReFS volume.

- [ ] Record Windows version, volume root, and whether the volume reports `FILE_SUPPORTS_USN_JOURNAL`.
- [ ] Run the ReFS capability classifier tests:

```powershell
$env:RUSTC = (& rustup which rustc).Trim()
$env:RUSTDOC = (& rustup which rustdoc).Trim()
rustup run stable cargo test -p ffinder-winfs-usn --test drive_discovery fixed_ntfs_and_refs_roots_report_usn_identity_capabilities -- --exact
```

- [ ] If a suitable ReFS USN volume exists, record the manual journal-query/read behavior separately from NTFS smoke evidence.
- [ ] Do not mark ReFS indexing as supported until the ReFS-specific journal-read and path reconstruction policy are implemented and verified.

## Reliability

- [ ] Run the opt-in folder baseline described in the repository's `docs/34_v1_baseline_results.md`. Record query latency, peak memory, refresh and stop time.
- [ ] Verify Stop during a long HUD query and Ctrl+C from the CLI. Check that subsequent searches still work.
- [ ] Verify entry 100,001 is searchable. Check partial coverage at depth 65 and under a constrained index budget. Confirm a stale cache can be searched and that offline edits are reconciled on restart.
- [ ] Run the [crash recovery checks](40_crash_recovery.md) against the release build. Verify restart inventory and interrupted cleanup.
- [ ] Verify clear, disable, cache directory removal, restart and re-enable on a private profile. Check custom settings directories are opt-in. Test failed staging and damaged policy recovery.
- [ ] Run `powershell.exe -NoProfile -File .\scripts\test-folder-endurance.ps1 -Seconds 28800 -IdleSeconds 600 -StaticFilesPerRoot 1000` from the repository root and retain the log from `artifacts/endurance/`. Check search p95 and p99, CPU, working set, private bytes, handles, time to converge and shutdown time. Confirm the restart inventory matches all 9,216 files.
- [ ] Exercise simultaneous clients during refresh and confirm older generations cannot restore a removed folder.

## Usability and action safety

- [ ] Start with an empty profile and add a folder from Search. Verify scroll access to the last folder and profile controls with at least nine folders.
- [ ] Check selection, keyboard focus, missing results, and access to commands with long paths and narrow windows at 100%, 150% and 200% Windows display scaling.
- [ ] Verify a new search cannot activate an old selection. Change a folder between pages and confirm the GUI refuses to mix generations.
- [ ] Confirm an invalid saved path is shown offline and removable without being scanned. Verify the default profile and folder list are private to the current account.

### Local Windows qualification

Run the following from the repository root in an interactive Windows session. The tray test creates a temporary icon, removes only that icon and injects a taskbar-created notification and left-click callback into the test window. It does not reboot Windows or restart Explorer.

```powershell
rustup run stable cargo test --locked -p ffinder-app --lib native_tray -- --ignored
rustup run stable cargo test --locked -p ffinder-gui --lib qualification
rustup run stable cargo test --locked -p ffinder-gui --lib responsiveness
```

The automated scale checks inspect rendered logical bounds and accessible names. Keep physical multi-monitor, assistive technology and direct notification-area checks separate.

## Candidate acceptance and rollback

- [ ] Verify ordinary files, zero-byte files and folders against the filesystem. Check UTC dates, hidden columns and long-path pagination.
- [ ] Run the upgrade and rollback sequence in [the administration guide](22_admin_guide.md). Restore the same root list, preferences, search results and sign-in setting.
- [ ] Record the commit, ZIP checksum, signature status, Windows version, test results and unresolved issues. Hold release for cross-account exposure, lost settings, missing rows after convergence, hung shutdown or failed rollback.
- [ ] Review the IPC, watcher and tray Windows boundaries independently before public distribution.

## Release Review

- [ ] Release notes list known limitations.
- [ ] Unsigned artifacts are labeled clearly.
- [ ] No telemetry is enabled.
- [ ] No proprietary names, assets, screenshots, or documentation text are included.
- [ ] Public release remains a draft until artifacts and notes are manually reviewed.
