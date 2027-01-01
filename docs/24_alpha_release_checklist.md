# Release Checklist

Use this list before you publish a release. The commands are in [Release and distribution](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/15_release_distribution.md). Record the results in a report such as [the one for 0.8.0](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/52_080_verification.md), and write down what was not checked.

## Build and package

- [ ] The release notes `docs/<version>.md` are written. README, user guide and known limitations match the release.
- [ ] `scripts/verify-rust.ps1` passes, with no other build running.
- [ ] `scripts/test-release-packaging.ps1` passes with WiX 5 installed, so that it checks the MSI too.
- [ ] `scripts/package-release.ps1 -Version <version> -ReleaseMsi` ran on the final commit. Any later change to code or packaged documents needs a new build.
- [ ] `SHA256SUMS.txt` matches the ZIP, the MSI and `RELEASE-METADATA.txt`.
- [ ] `RELEASE-METADATA.txt` names the right version, `access=per-user`, `msi-purpose=release` and the signing state.
- [ ] The ZIP holds `bin/ffinder.exe` as its only program, the runtime DLLs, the licenses, `THIRD-PARTY-LICENSES.txt`, `RUST-LIBRARY-LICENSES.html`, `NOTICE`, `SECURITY.md` and the documents.

## Sign and publish

- [ ] The publisher signed the MSI with `scripts/sign-release.ps1`. The key and its password never leave the publisher.
- [ ] The source is pushed, and the tag `v<version>` points to the commit that was built.
- [ ] The GitHub release starts as a draft with five files: MSI, `.minisig`, ZIP, `SHA256SUMS.txt` and `RELEASE-METADATA.txt`.
- [ ] The files downloaded from the draft equal the local ones.
- [ ] After publishing as latest: download the files without an account, and check checksums and signature again.
- [ ] Update an installed copy from inside FFinder.

## Manual checks

- [ ] Extract the ZIP on a clean Windows PC or VM and check its checksum.
- [ ] Open `bin\ffinder.exe`. One window opens and one blue magnifier with an F appears near the clock. Check the quiet start with `ffinder tray`.
- [ ] Check a click on the icon, **Index status**, **Restart service**, **Shut down server**, **Exit FFinder**, a restart of Explorer and a high-DPI screen.
- [ ] Close the window. The icon and indexing stay, and the window opens again with the same results.
- [ ] Create a file in an indexed folder and find it.
- [ ] Choose **Shut down server**. The window says that the service is unavailable and what to do.
- [ ] **Search privacy** is shown on the first start.
- [ ] Try each file tool on test files: rename and undo, move, copy, compare, tags, contents, archives and conversion.

## Account isolation

- [ ] On a clean VM, create two standard accounts. Start the extracted app as each user and index distinct synthetic folders.
- [ ] Verify independent search results, settings, shutdown and login startup.
- [ ] From the second account, confirm a connection to the first account's pipe is denied. Verify no roots or search results changed.
- [ ] Restart both applications, then repeat after sign-out and reboot.
- [ ] Confirm no machine service, shared root file or system `PATH` entry is created. Check a portable upgrade and a rollback with settings kept.
- [ ] Record the Windows version, build hash and results without collecting private paths.

## Installer

Use a disposable Windows PC or VM.

- [ ] Install as a standard user. No machine service and no `PATH` entry appear. Nothing starts at sign-in unless it was chosen. A second account does not get the installation.
- [ ] Set up two folders with exclusions, a saved search and a choice for the saved index. Update, then check the settings and a search.
- [ ] Test an update with FFinder running, a repair, a refused downgrade and a failed update that rolls back.
- [ ] An update keeps the choice for sign-in and Explorer.
- [ ] Uninstall. The program, shortcut and sign-in entry are gone. The settings and the user's files stay, and so does the sign-in entry of a portable copy.
- [ ] Run `scripts/test-msi-lifecycle.ps1` as described in [installer lifecycle](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/46_installer_lifecycle.md).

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
- [ ] Do not call ReFS supported until it is tested.

## Reliability

- [ ] Run the opt-in folder baseline described in the repository's `docs/34_v1_baseline_results.md`. Record query latency, peak memory, refresh and stop time.
- [ ] Verify Stop during a long HUD query and Ctrl+C from the CLI. Check that subsequent searches still work.
- [ ] Verify entry 100,001 is searchable. Check partial coverage at depth 65 and under a constrained index budget. Confirm a stale cache can be searched and that offline edits are reconciled on restart.
- [ ] Run the [crash recovery checks](https://github.com/AndriiLavrekha/FFinder/blob/main/docs/40_crash_recovery.md) against the release build. Verify restart inventory and interrupted cleanup.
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
- [ ] Record the commit, ZIP checksum, signature status, Windows version, test results and unresolved issues. Do not release with cross-account exposure, lost settings, missing rows after convergence, hung shutdown or failed rollback.
- [ ] Review the IPC, watcher and tray Windows boundaries independently before public distribution.

## Final review

- [ ] The release notes name the main limits and say that the program is unsigned.
- [ ] There is no telemetry, and no network access that the user did not allow.
- [ ] No names, pictures or texts of other products were copied. Screenshots show invented files only.
- [ ] No private paths, names or keys are in the commits or the release files.
