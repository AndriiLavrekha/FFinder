# Release and Distribution Plan

> Current preview scope supersedes the older installed-service design below. Only the private per-user ZIP ships. See [the security model](25_security_model.md) and [the release checklist](24_alpha_release_checklist.md).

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

The private preview ships one portable x64 ZIP containing the unified executable, runtime libraries and documentation. No machine service or MSI is offered. The WiX database fixture remains a developer check.

```powershell
.\scripts\test-release-packaging.ps1
.\scripts\package-release.ps1 -Version 0.0.0-private-preview.7 -NoMsi
```

The version must be a numeric three-part version with an optional prerelease or build suffix. The script validates it before constructing staging paths. It builds with Cargo.lock, writes the executable SHA-256 and signature status into RELEASE-METADATA.txt and records checksums for both the ZIP and the external metadata.

## Signing and trust

The private build is unsigned. An official release requires an approved signing identity. Sign and timestamp the final executable in the publisher's secure signing environment, then stage the already signed executable with a separately approved certificate thumbprint. Keep private keys out of this repository, command arguments and release artifacts.

```powershell
.\scripts\package-release.ps1 -Version $version -Official -SkipBuild -TargetDir $signedBinaryDirectory -ExpectedSignerThumbprint $approvedThumbprint
```

This gate checks Windows trust, an embedded Authenticode signature, an exact signer thumbprint and a timestamp certificate on the source, staged and extracted executable. It checks the bundled Microsoft runtime signatures after extraction. The official path rejects test installers and requires a pre-signed input. Default output is marked private-preview. The gate never signs a file. The thumbprint identifies the certificate. Artifact hashes use SHA-256. Verify again after extraction. A checksum distributed alongside a ZIP does not establish publisher identity.

### Publisher handoff

Before signing, obtain a named review of the exact source revision and record the unsigned executable hash. Copy that approved build into an isolated signing directory. For a Windows user-store certificate, use the SDK SignTool path, approved public certificate thumbprint and publisher-approved RFC 3161 endpoint. For managed signing, use the organization's signing provider instead. Never include a key or token in the handoff.

```powershell
$exe = Join-Path $signedBinaryDirectory 'ffinder.exe'
if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $reviewedHash) { throw 'Reviewed build mismatch' }
& $signTool sign /sha1 $approvedThumbprint /fd SHA256 /tr $timestampUrl /td SHA256 $exe
if ($LASTEXITCODE -ne 0) { throw 'Signing or timestamp failed' }
& $signTool verify /pa /all /tw $exe
if ($LASTEXITCODE -ne 0) { throw 'Signature verification failed' }
```

SignTool's `/sha1` identifies the certificate by thumbprint. The file and timestamp digests use SHA-256. Run the official packaging command above with the reviewed version. Recheck the resulting ZIP on a clean Windows system, record the new hashes and repeat the application smoke tests. MSI fixtures remain excluded from public release.

## GitHub Release Automation

The release workflow stages preview artifacts for manual review with read-only repository permissions. The version is passed as data and validated by the packaging script. No signing key, automatic publication or installer upload is configured. Keep the public release on hold until [the checklist](24_alpha_release_checklist.md) is satisfied.

## Publishing an update

The update key is separate from Windows code signing. Create it once with [minisign](https://jedisct1.github.io/minisign/), choose a strong password and keep an offline backup. The private key must never enter this repository or GitHub. If it is lost, users must install one release by hand.

```powershell
minisign -G -E -p assets/update-key.pub -s "$HOME\.minisign\ffinder.key"
```

For each release, use a plain `x.y.z` version:

```powershell
.\scripts\package-release.ps1 -Version 0.4.1 -ReleaseMsi
.\scripts\sign-release.ps1 -Version 0.4.1
```

Publish the MSI, its `.minisig` file, the ZIP, `SHA256SUMS.txt` and `RELEASE-METADATA.txt` under the tag `v0.4.1` and mark it as the latest release. The updater depends on these exact names.

## Versioning

The packaging script builds the version into the executable. When building separately for `-SkipBuild`, set the `FFINDER_VERSION` environment variable to the same version first. A mismatch is rejected. The app tells users about a release only when GitHub marks it as the latest release and its tag is a semantic version such as `v0.4.0`.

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
