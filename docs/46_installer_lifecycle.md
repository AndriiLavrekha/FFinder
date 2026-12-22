# Phase 17 login startup and installer lifecycle

December 22, 2026 · Windows x64 · private Preview 17

## Ownership

The portable ZIP remains the only private preview for users. The per-user MSI remains experimental. Windows Installer owns a separate optional feature called `LoginStartup` for its installed copy. Its level is 2 against a default install level of 1, so a normal new installation leaves startup disabled.

The same three commands apply to both packages. Run them from the intended copy.

```powershell
.\bin\ffinder.exe admin startup status
.\bin\ffinder.exe admin startup enable
.\bin\ffinder.exe admin startup disable
```

The installed executable matches its registered path under HKCU and looks up the product by the fixed application component GUID. It queries or configures the feature through Windows Installer. If that lookup fails for the registered copy, FFinder reports the error. The feature owns the quoted tray command in `FFinderInstalledTray`. The portable command continues to use `FFinderTray`. Avoid enabling both. Status describes registration, which Windows login policy can override.

## Local results

- Formatting, strict Clippy and 536 active tests passed. Eleven tests were ignored. Four optimized service integration tests passed. The existing portable startup round trip used a temporary test value, leaving the production login registration alone.
- Seven MSI database fixtures passed checks for feature defaults, component ownership, quoted startup command, migration and removal sequencing. Reversed versions and a modified MSI failed preflight as expected.
- Two local MSI fixtures packaged the same optimized Preview 17 executable under different installer versions. Read-only inspection verified checksums, databases and ordering. These packages test installer mechanics. They do not model an older application binary.
- The extracted Preview 17 ZIP passed access-denial recovery, rename, deletion, search and shutdown checks. A separate Preview 16 → 17 → 16 portable test kept the two-folder configuration, saved filter and cache preference byte-identical. Both locations stayed searchable and case-insensitive exclusions held.

## Reproduce the preflight

Use trusted local builds only. The checksum files detect changes and do not authenticate a publisher. After a locked release build, run from the workspace root.

```powershell
.\scripts\package-release.ps1 -Version 0.0.0-test -SkipBuild -TestMsi -OutputDir target/phase17-msi-baseline
.\scripts\package-release.ps1 -Version 0.0.0-private-preview.17 -SkipBuild -TestMsi -OutputDir target/phase17-msi-test
.\scripts\test-msi-lifecycle.ps1 -Before target/phase17-msi-baseline -After target/phase17-msi-test
```

The last command checks both MSI packages without running an installer or launching FFinder. The packaging suite also covers the preflight with fake payloads. Never install those fake fixtures.

## Live Windows host test

On December 22, 2026 the six real Windows Installer transactions ran on Windows build 26300 in a non-elevated 64-bit session. The account had no installation, FFinder profile, shortcut, startup registration, running host or legacy service before the test. The user authorized temporary installation and startup changes. The two trusted fixture versions were 0.0.0 and 0.0.17, both carrying the same Preview 17 binary from commit 8d160f3.

| Operation | Observed result |
| --- | --- |
| Install baseline | Exit 0. Installed executable hash and shortcut verified. Startup off by default. |
| Upgrade after enabling startup | Exit 0. Sign-in command and feature state preserved. |
| Attempt downgrade | Exit 1603 with the expected newer-version launch condition. The newer package and settings remained intact. |
| Uninstall while startup enabled | Exit 0. Registration, installer markers, application directory and shortcut removed. |
| Reinstall | Exit 0. Startup off again. Explicit enable and disable verified. |
| Final uninstall | Exit 0. No application, shortcut, installer markers, login entry, process or service remained. |

The saved filter profile and cache opt-out hashes stayed unchanged through all transitions. After comparing the retained settings to a separately generated control, the test profile was moved into the temporary evidence directory. Windows Installer logs and test files remain local. The original account had no FFinder profile and the active profile path was absent again after cleanup.

This covers a clean **application state** on an existing Windows development host. It cannot establish clean-OS prerequisites, binary replacement across distinct builds or sign-in behavior after a reboot.

## Additional clean-system testing

Use an isolated clean Windows guest, a standard account and 64-bit PowerShell. Transfer the two trusted fixture directories plus `scripts/test-msi-lifecycle.ps1` and `scripts/inspect-msi-database.ps1`, retaining relative paths. Recheck the hashes against the trusted build output.

**Only inside the disposable guest**, adding `-Execute` to the preflight command performs real installation, login startup changes, upgrade, attempted downgrade, uninstall, reinstall and final uninstall. It checks the installed version and binary, sign-in state, shortcut, cache opt-out and saved filter. The script refuses preexisting FFinder paths, registrations, running processes or a legacy service. It stops on the first failure. Retain the local verbose logs for review, redact account paths before sharing, and revert the guest snapshot afterward.

Test upgrades between different executable builds, actual sign-in, preservation of a separate portable registration, locked files, repair, failed upgrade rollback and two-account isolation separately. See the [release checklist](24_alpha_release_checklist.md#installed-release-checks). Public release still requires independent security review, trusted signing and extended endurance evidence.
