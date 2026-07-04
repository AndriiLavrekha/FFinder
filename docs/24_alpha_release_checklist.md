# Alpha Release Checklist

Status: Phase 09 release gate

Use this checklist before publishing any public alpha artifact.

## Build And Package

- [ ] Build on Windows with the repository Rust toolchain.
- [ ] Run `scripts/verify-rust.ps1`.
- [ ] Run `scripts/test-release-packaging.ps1`.
- [ ] Run `scripts/package-release.ps1 -Version <version> -NoMsi`.
- [ ] Confirm `FFinder-<version>-windows-x64.zip` exists.
- [ ] Confirm `SHA256SUMS.txt` includes every uploaded artifact.
- [ ] Confirm `RELEASE-METADATA.txt` labels unsigned and MSI status.

## Artifact Contents

- [ ] `bin/ffinder.exe`
- [ ] `bin/ffinder-gui.exe`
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
- [ ] Run `bin\ffinder-gui.exe`.
- [ ] Confirm service-unavailable messaging is actionable when no service is running.
- [ ] Confirm GUI warning about local system-wide metadata visibility appears.
- [ ] Confirm docs explain that portable mode does not install a service.

## Release Review

- [ ] Release notes list known limitations.
- [ ] Unsigned artifacts are labeled clearly.
- [ ] No telemetry is enabled.
- [ ] No proprietary names, assets, screenshots, or documentation text are included.
- [ ] Public release remains a draft until artifacts and notes are manually reviewed.
