# MSI Installer Design

- Date: 2026-07-23
- Status: Approved
- Scope: produce a configurable `.msi` installer for the unified `ffinder.exe` as a standard output of release packaging, alongside the existing portable ZIP.
- Related: `docs/superpowers/specs/2026-07-22-unified-app-shell-design.md`, ADR 0002, ADR 0005, `docs/35_unified_app_shell.md`.

## 1. Problem

Packaging currently produces only a portable ZIP; `scripts/package-release.ps1` throws unless `-NoMsi` is passed. Installation, startup registration, PATH, and shortcuts are manual `ffinder admin` steps. The user wants a real MSI where the install-time configuration is chosen with tick boxes.

This supersedes the earlier "MSI deferred until the broader project is complete" note: the unified shell is implemented, so the prerequisite is met and the user explicitly requested the installer.

## 2. Decisions (user-confirmed 2026-07-23)

1. **Toolchain:** WiX **v5** (pinned `5.0.2`) through the single `wix` CLI (dotnet tool). Declarative `.wxs` sources live in the repository. The build machine needs the `wix` tool plus the UI and Util extensions; the packaging script fails with installation guidance when they are missing. WiX v7 is intentionally avoided because it requires accepting the Open Source Maintenance Fee EULA (`WIX7015`); v5 has no such gate.
2. **Install options (tick boxes):** background service install, automatic service start at boot, tray at login, add to PATH, start-menu shortcut, plus a launch-tray-now checkbox on the exit dialog.
3. **Scope:** per-machine (Program Files, UAC). Required for the Windows service. The tray-at-login registration applies to the installing user; other users run `ffinder admin startup enable` themselves (documented).
4. **Pipeline:** MSI is built by default; the existing `-NoMsi` switch skips it.

## 3. WiX authoring

Files:

- `installer/Package.wxs` — package definition, directories, components, features/conditions, service install, upgrade logic.
- `installer/ConfigDlg.wxs` — custom configuration dialog with the tick boxes, inserted into the `WixUI_InstallDir` sequence.

Package shape:

- `Package` per-machine, x64, embedded cab (`MediaTemplate EmbedCab="yes"`), fixed `UpgradeCode` GUID committed in the source, `MajorUpgrade` with `Schedule="afterInstallInitialize"` and downgrade message.
- Install root `ProgramFiles64Folder\FFinder\bin` for binaries; docs under `ProgramFiles64Folder\FFinder\docs`.
- Payload: `bin/ffinder.exe`, the six MSVC runtime DLLs, `README.md`, licenses, `NOTICE`, `SECURITY.md`, operational docs — same set as the portable ZIP staging tree, passed to `wix build` via preprocessor variables pointing at the staging directory.
- `ProductVersion` is the numeric `x.y.z` derived from the release version by stripping any prerelease suffix (`0.5.0-unified` → `0.5.0`).

Configuration properties (all `Secure="yes"`, defaults in parentheses):

| Property | Checkbox | Effect |
|---|---|---|
| `INSTALL_SERVICE` (1) | Install the FFinder background service | `ServiceInstall`/`ServiceControl` components |
| `SERVICE_AUTOSTART` (1) | Start the service automatically at boot | selects the auto-start service component over the demand-start one |
| `TRAY_STARTUP` (1) | Start the FFinder tray at login (current user) | HKCU Run registry component |
| `ADD_TO_PATH` (0) | Add FFinder to the system PATH | `Environment` component (system PATH, append) |
| `STARTMENU_SHORTCUT` (1) | Start-menu shortcut | shortcut component launching `ffinder.exe tray` |

Mechanics:

- **Service:** two mutually exclusive components, each with `ServiceInstall` (`Type="ownProcess"`, `Account="LocalSystem"`, `Arguments='service --windows-service'`, `ErrorControl="normal"`) differing only in `Start="auto"` vs `Start="demand"`, conditioned on `INSTALL_SERVICE`/`SERVICE_AUTOSTART`. `ServiceControl` stops and removes the service on uninstall and stops it before upgrade file replacement; start-on-install only for the auto-start variant. The service command line omits `--folder-root-config`: the runtime default (`%ProgramData%\FFinder\folder-roots.ffroots`) applies. Service name `FFinderService` (existing constant).
- **Tray at login:** HKCU `Software\Microsoft\Windows\CurrentVersion\Run` value `FFinderTray` = `"[#ffinder.exe]" tray` in a component conditioned on `TRAY_STARTUP`. Per-machine package writing HKCU triggers ICE38/ICE57-class validation warnings; they are accepted and documented (registration intentionally targets the installing user; uninstall removes it for that user).
- **PATH:** `Environment` element (`System="yes"`, `Part="last"`, `Action="set"`) on the bin directory, conditioned on `ADD_TO_PATH`.
- **Shortcut:** start-menu shortcut "FFinder" → `ffinder.exe tray`, conditioned on `STARTMENU_SHORTCUT`, with the standard uninstall-cleanup registry keypath.
- **Launch on exit:** `WIXUI_EXITDIALOGOPTIONALCHECKBOX` + `WixShellExecTarget`/`WixShellExec` custom action (Util extension) launching `ffinder.exe tray` — the only custom action in the package.
- **UI:** `WixUI_InstallDir` with `ConfigDlg` (the checkbox page) inserted between the install-dir and verify-ready dialogs. `WIXUI_INSTALLDIR` bound to the FFinder root directory.

## 4. Packaging pipeline

`scripts/package-release.ps1`:

- Builds the MSI by default after staging; `-NoMsi` skips exactly as today.
- Locates the `wix` CLI (`Get-Command wix`); on failure throws with guidance: `dotnet tool install --global wix` and `wix extension add -g WixToolset.UI.wixext WixToolset.Util.wixext`.
- Invokes `wix build installer/Package.wxs installer/ConfigDlg.wxs -arch x64 -d Version=<x.y.z> -d StagingDir=<staging package root> -ext WixToolset.UI.wixext -ext WixToolset.Util.wixext -o <out>/FFinder-<version>-windows-x64.msi`.
- Adds the MSI to `SHA256SUMS.txt`; metadata row `msi=built` (or `msi=not-built` with `-NoMsi`); MSI remains unsigned like the ZIP (`signing=unsigned`).

## 5. Testing

- `scripts/test-release-packaging.ps1`:
  - existing fake-fixture ZIP assertions keep running with `-NoMsi` (unchanged baseline);
  - new MSI section: when `wix` is available, build the MSI from the fake staging fixture and validate the MSI database through the `WindowsInstaller.Installer` COM API — ProductName/ProductVersion properties, the five configuration properties with their defaults, `ServiceInstall` rows (auto and demand variants, name `FFinderService`, arguments containing `service --windows-service`), Run-key `Registry` row, PATH `Environment` row, `Shortcut` row, and `Upgrade` table presence;
  - when `wix` is missing, print an explicit `SKIPPED: wix CLI not installed` line and exit successfully (the ZIP assertions still gate).
- CI (`.github/workflows/ci.yml` and `release.yml`): install the wix dotnet tool + extensions before the packaging test/build so the MSI path is exercised routinely.
- Clean-VM smoke checklist gains MSI steps: install with all boxes ticked → service RUNNING + auto-start, tray Run value present, PATH updated, shortcut works, launch-on-exit works; uninstall → service gone, Run value gone, PATH restored, shortcut gone, `%ProgramData%\FFinder` retained (documented Data Retention posture).

## 6. Documentation

- `docs/22_admin_guide.md`: MSI install/uninstall/upgrade section, silent install examples (`msiexec /i ... /qn INSTALL_SERVICE=1 SERVICE_AUTOSTART=1 ADD_TO_PATH=1`), per-user tray caveat.
- `docs/21_user_guide.md`: MSI as the recommended install path; portable ZIP remains.
- `docs/15_release_distribution.md`, `docs/26_known_limitations.md` (MSI no longer "not built"; unsigned MSI warning), `docs/24_alpha_release_checklist.md` (MSI smoke steps), `docs/README.md` if a new doc is added (none planned — existing docs absorb it).
- Data retention: uninstall removes binaries, service, shortcuts, PATH entry, and the installing user's Run value; it retains `%ProgramData%\FFinder` and per-user profiles.

## 7. Out of scope / deferred

Code signing (MSI stays unsigned with the existing labeling), dual per-user scope, localization beyond en-US, MSI-driven folder-root configuration UI, ARM64 packages, bootstrapper/bundle (single MSI only).
