# Release and Distribution Plan

Status: accepted baseline

FFinder will be hosted as a public GitHub repository and distributed through GitHub Releases.

## Release Channels

### Source

The GitHub repository is the source of truth. Users and contributors can build manually from source after the Rust workspace exists.

Expected future source build flow:

```powershell
git clone https://github.com/AndriiLavrekha/FFinder.git
cd FFinder
cargo build --release
cargo test --workspace
```

The repository owner is `AndriiLavrekha`.

### Windows binaries

Each public release should attach:

- portable ZIP: `FFinder-<version>-windows-x64.zip`;
- installer: `FFinder-<version>-windows-x64.msi`;
- checksum file: `SHA256SUMS.txt`;
- release notes with known limitations, upgrade notes, and security posture.

Pre-alpha builds may provide only the portable ZIP while installer work is still unstable.

Current Phase 09 packaging provides a repeatable portable ZIP path through:

```powershell
.\scripts\test-release-packaging.ps1
.\scripts\package-release.ps1 -Version 0.4.0-preview -NoMsi
```

The package script emits `FFinder-<version>-windows-x64.zip`, `SHA256SUMS.txt`, and `RELEASE-METADATA.txt`. The portable ZIP places the MSVC runtime DLLs beside the Windows binaries so a clean machine does not need a separately installed VC++ runtime. The metadata file labels preview artifacts as unsigned, records `msvc-runtime=bundled-in-bin`, and records `msi=not-built` when MSI output is intentionally omitted.

## Installer Strategy

MVP installer target: MSI built with WiX Toolset after the service and CLI paths stabilize.

As of the Phase 09 portable packaging checkpoint, MSI output is blocked because there is no production Windows service executable or installer project. The package script fails clearly unless `-NoMsi` is provided.

Installer responsibilities:

- install the FFinder service;
- install the GUI and CLI;
- add the CLI to PATH only with user consent;
- create uninstall entries;
- expose repair/uninstall behavior;
- show the MVP system-wide metadata visibility warning;
- avoid collecting telemetry or enabling remote APIs.

Portable ZIP responsibilities:

- include the single unified `ffinder.exe` (CLI, tray/HUD, and service roles in one binary);
- include `README`, `LICENSE`, `NOTICE`, and checksum instructions;
- avoid installing the service automatically.

## Signing and Trust

Public alpha should use signed binaries and a signed installer when practical. Unsigned pre-alpha builds are acceptable only if release notes clearly state that Windows may show warnings.

Every release must include SHA-256 checksums. Release automation should generate checksums in CI and upload them with the artifacts.

## GitHub Release Automation

Recommended CI shape:

1. Run formatting, linting, tests, and Windows integration tests.
2. Build release binaries on Windows.
3. Build portable ZIP.
4. Build MSI after installer project exists.
5. Generate `SHA256SUMS.txt`.
6. Attach artifacts to a draft GitHub Release.
7. Publish only after manual review of release notes and artifacts.

## Versioning

Use semantic versioning once public releases begin.

Before the first stable release, use `0.x.y` versions:

- `0.1.0`: first proof-of-concept release, if useful;
- `0.2.0`: persistent index and query prototype;
- `0.3.0`: service/IPC prototype;
- `0.4.0`: GUI/CLI MVP preview;
- `1.0.0`: only after install, indexing, query, update replay, crash recovery, and security warnings are reliable.

## Release Gate

Do not publish a public alpha unless:

- release notes list known limitations;
- checksums are attached;
- license and notice files are included;
- no Everything/Voidtools assets, docs, branding, or compatibility claims are present;
- remote API and content indexing are disabled or absent;
- MVP metadata visibility warning is shown by installer or first-run flow.
