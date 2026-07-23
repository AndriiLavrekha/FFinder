# MSI Installer Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Release packaging emits a configurable per-machine `.msi` (WiX v5/v6) for the unified `ffinder.exe` alongside the portable ZIP, with tick-box install options (service, auto-start, tray at login, PATH, shortcut, launch-now).

**Architecture:** Declarative WiX sources in `installer/` (`Package.wxs` + `ConfigDlg.wxs`), built by `scripts/package-release.ps1` through the `wix` CLI with UI/Util extensions; MSI database validated in `scripts/test-release-packaging.ps1` via the WindowsInstaller COM API, skipping cleanly when `wix` is absent. Spec: `docs/superpowers/specs/2026-07-23-msi-installer-design.md`.

**Tech Stack:** WiX v5/v6 (dotnet tool), Windows Installer, PowerShell 5.1 scripts.

---

> **Status: COMPLETE (local); interactive install VM-gated** (2026-07-23). Commits `da640b8` (WiX sources), `db1af4c` (packaging script + database-validation test + child-process validator), `332cd2b` (CI/release + docs). WiX pinned to v5.0.2 (v7 requires the OSMF EULA). Real `package-release.ps1 -Version 0.5.0-unified` produced a 3.7 MB MSI whose database was verified (all 5 config properties + defaults, both ServiceInstall variants, HKCU Run, system PATH, shortcut, upgrade rows); `test-release-packaging.ps1` and full `verify-rust.ps1` green. Remaining: interactive/silent `msiexec` install/uninstall/upgrade on the clean VM (checklist in `docs/24_alpha_release_checklist.md`), user-gated.

### Task 1: Build-machine tooling

- [ ] `dotnet tool install --global wix` (SDK 9 already present); `wix extension add -g WixToolset.UI.wixext WixToolset.Util.wixext`; record versions.

### Task 2: WiX sources

**Files:** Create `installer/Package.wxs`, `installer/ConfigDlg.wxs`.

- [ ] Author per spec §3: per-machine x64 package, fixed UpgradeCode, MajorUpgrade, embedded cab, staging-dir payload via `-d StagingDir`, five Secure properties with defaults, conditioned components (two ServiceInstall variants, HKCU Run, PATH Environment, start-menu shortcut), WixUI_InstallDir + ConfigDlg checkbox page, exit-dialog launch-tray checkbox (WixShellExec).
- [ ] `wix build` compiles standalone against a scratch staging dir (manual RED/GREEN loop for authoring errors).

### Task 3: Packaging test (RED)

**Files:** Modify `scripts/test-release-packaging.ps1`.

- [ ] Keep the existing fixture run on `-NoMsi` (baseline unchanged).
- [ ] Add MSI section per spec §5: build from the fake fixture when `wix` exists; validate via `WindowsInstaller.Installer` COM — ProductName/Version, the five properties with defaults, ServiceInstall rows (auto+demand, `FFinderService`, args contain `service --windows-service`), Run-key Registry row, PATH Environment row, Shortcut row, Upgrade table. `SKIPPED: wix CLI not installed` + success when absent.
- [ ] Run → FAIL (package script still throws without `-NoMsi` / produces no MSI).

### Task 4: Packaging script (GREEN)

**Files:** Modify `scripts/package-release.ps1`.

- [ ] Default MSI build after staging; `-NoMsi` skips; missing `wix` throws with install guidance; numeric ProductVersion derived by stripping prerelease suffix; MSI added to SHA256SUMS; metadata `msi=built|not-built`.
- [ ] `test-release-packaging.ps1` → PASS (MSI section exercised, wix installed in Task 1). Real `package-release.ps1 -Version 0.5.0-unified` build produces zip + msi.

### Task 5: CI + docs

**Files:** Modify `.github/workflows/ci.yml`, `.github/workflows/release.yml`, `docs/22_admin_guide.md`, `docs/21_user_guide.md`, `docs/15_release_distribution.md`, `docs/26_known_limitations.md`, `docs/24_alpha_release_checklist.md`.

- [ ] CI/release workflows install wix + extensions before packaging steps.
- [ ] Docs per spec §6 (MSI install/uninstall/upgrade, silent-install properties, per-user tray caveat, data retention, checklist MSI smoke steps).

### Verification

- `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-release-packaging.ps1` (MSI section active locally).
- Real package build; inspect MSI database via COM; local interactive `msiexec` install is user-gated (elevation) → clean-VM smoke checklist.
- `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1` (regression gate; no Rust changes expected).
- `rtk git diff --check`.
