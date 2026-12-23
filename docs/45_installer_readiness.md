# Phase 16 installer and dependency checks

December 22, 2026 · Windows x64 · private Preview 16

## Distribution decision

The unsigned portable ZIP remains the only preview artifact for users. The WiX 5 MSI is an experimental local fixture. No Windows Installer transaction ran on the development machine. The VM stayed off.

The retired machine-wide package attempted to register a LocalSystem service even though the app only supports per-user operation. Its replacement uses a distinct upgrade family, installs under `%LOCALAPPDATA%\Programs\FFinder` and creates an interactive Start menu shortcut. There are no service, system PATH, automatic startup or custom action tables. Installer markers live under `HKCU\Software\FFinder\Installer`. The app profile and cache under `%LOCALAPPDATA%\FFinder` are outside the installer tree.

The default packaging command builds only a ZIP. The fixture uses a separate output directory by default. A ZIP-only run rejects a same-version MSI in its output directory. Both release workflows use WiX 5.0.2 without the previous UI or Util extensions. The release workflow uploads only the ZIP, checksums and metadata.

## Version and removal tests

For the MSI only, major, minor and patch are each 0–255. The numeric third field equals 256 times the patch plus a sequence. Test builds use zero, private previews use 1–254 and a final release uses 255. Unknown suffixes and build metadata are rejected to prevent collisions. The numeric version determines the product code. Never publish different binaries under the same release version.

| Fixture label | MSI ProductVersion |
| --- | --- |
| 0.0.0-test | 0.0.0 |
| 0.0.0-private-preview.15 | 0.0.15 |
| 0.0.0-private-preview.16 | 0.0.16 |
| 0.0.0 | 0.0.255 |
| 0.0.1-private-preview.1 | 0.0.257 |
| 255.255.255 | 255.255.65535 |

All six fixtures passed read-only database checks covering version identity, upgrade ranges, downgrade detection and launch condition, removal inside the install transaction, per-user directories, shortcut and registry targets, and empty-directory cleanup. Six invalid inputs were rejected before staging. The actual release executable was also packaged separately and all 22 extracted MSI payload file hashes matched the corresponding staged ZIP files.

## Local validation

- Formatting, strict Clippy and 535 tests passed with 11 ignored. All four optimized service integration tests passed.
- ZIP and metadata hashes matched. The smoke check covered an inaccessible subfolder, recovery, removal of a deleted path, rename and clean shutdown.
- The portable Preview 15 → 16 → 15 sequence used two synthetic folders, a case-insensitive extension exclusion and a saved filter. Folder configuration, profile and cache policy hashes stayed identical. Both snapshots were present and search reflected an offline rename.

## Dependency audit

RustSec database revision `e333f6553aec20a43f15246f83b2054bc0b64ca2` contained 1,683 advisories. Compatible lockfile updates resolved the url and webbrowser vulnerability matches, the rustix unsoundness warning, three yanked versions and the wayland-scanner branch of quick-xml. Updating ab_glyph with owned_ttf_parser was necessary for compilation.

**The full lockfile audit still exits with code 1.** RUSTSEC-2026-0194 and RUSTSEC-2026-0195 apply to quick-xml 0.38.4 under zbus_xml in the Unix accessibility stack. Neither matched the resolved Windows x64 normal/build tree for ffinder-app. Five maintenance warnings remain. chrono and ttf-parser are in the Windows tree. zbus_names, zvariant and zvariant_derive are not. Recheck advisories and review maintenance options before release.

## Reproduce

```powershell
powershell.exe -NoProfile -File scripts/verify-rust.ps1 -TargetDir target/phase13-check
powershell.exe -NoProfile -File scripts/test-release-packaging.ps1
cargo audit
rustup run stable cargo tree --locked -p ffinder-app --target x86_64-pc-windows-msvc --edges normal,build --prefix none
```

Local fixture inspection after a release build, without installing anything

```powershell
# Build with $env:FFINDER_VERSION set to the same version. A mismatch is rejected.
.\scripts\package-release.ps1 -Version 0.0.0-private-preview.16 -SkipBuild -TestMsi -OutputDir target/phase16-msi-test
$msi = (Get-Item target/phase16-msi-test/FFinder-0.0.0-private-preview.16-windows-x64.msi).FullName
powershell.exe -NoProfile -File scripts/inspect-msi-database.ps1 -MsiPath $msi -ExpectedVersion 0.0.16
```

## Remaining gates

Follow the [installed release checks](24_alpha_release_checklist.md#installed-release-checks) on a disposable clean system. In particular verify live upgrades, same-version maintenance, blocked downgrades, rollback on failure, locked binaries, uninstall and reinstall. Startup registration is owned by the app. A manually enabled login entry may survive uninstall. The installer remains withheld pending this check, independent review, account isolation, signing and endurance evidence.
