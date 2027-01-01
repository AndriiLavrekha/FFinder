# Release and Distribution

How FFinder is built, signed and published. Work through the [release checklist](24_alpha_release_checklist.md) at the same time.

## What a release contains

Releases are on [GitHub](https://github.com/AndriiLavrekha/FFinder/releases). A release has five files:

| File | Purpose |
| --- | --- |
| `FFinder-<version>-windows-x64.msi` | Installer for the current account. The install script and the update in FFinder use it |
| `FFinder-<version>-windows-x64.msi.minisig` | Signature of the installer, made with the update key |
| `FFinder-<version>-windows-x64.zip` | Portable copy |
| `SHA256SUMS.txt` | Checksums of the MSI, the ZIP and the metadata |
| `RELEASE-METADATA.txt` | Version, signing state and checksum of the program |

**The updater and the install script depend on these exact names.**

Users run the install script `scripts/install.ps1` from `main`, so a change to it reaches them at once.

## Publish a release

1. Write `docs/<version>.md` and update README, user guide and known limitations. Commit.
2. Run the checks, one after the other:

   ```powershell
   .\scripts\verify-rust.ps1
   .\scripts\test-release-packaging.ps1
   ```

3. Build. The version is a plain `x.y.z`:

   ```powershell
   .\scripts\package-release.ps1 -Version 0.8.0 -ReleaseMsi -OutputDir artifacts/0.8.0
   ```

   This also collects the licenses of all libraries and fonts in the program. It stops if a library has no license text. Then add the text to `installer/licenses`.

   The program must not contain the path of your home folder, because it shows your Windows user name. The script removes it from the library paths and stops if it still finds one.

4. Test the packaged program, not only the source build.
5. Sign the installer. minisign asks for the password of the key:

   ```powershell
   .\scripts\sign-release.ps1 -Version 0.8.0 -Directory artifacts/0.8.0
   ```

6. Push the commit that was built, and tag it `v0.8.0`.
7. Create a draft release with the five files and the text of the release notes. Download the files and compare them.
8. Publish it as the latest release. Download the files again without an account and check them.

After step 8, copies with automatic updates install the new version. If something is wrong, mark the previous release as latest. That stops further updates, but does not bring back the old version on PCs that already updated.

GitHub Actions is switched off for the public repository, so the checks do not run there by themselves. Run them on your PC.

## Test packages

`package-release.ps1 -Version <version>-preview -NoMsi` builds only a ZIP and marks it as a private preview. `-SkipBuild -TestMsi` builds an MSI for database checks. Do not publish either.

## Update key

The update key is separate from Windows code signing, see [ADR 0007](adr/0007-update-notice-and-release-signing.md). It was created once:

```powershell
minisign -G -E -p assets/update-key.pub -s "$HOME\.minisign\ffinder.key"
```

Keep the password strong and an offline backup of the key. The private key must never enter this repository or GitHub. If it is lost, users must install one release by hand.

## Windows code signing (not in use yet)

The program and the MSI have no Windows certificate. The scripts are ready for one. Sign and timestamp the program in the publisher's secure environment, then package the signed program:

```powershell
.\scripts\package-release.ps1 -Version $version -Official -SkipBuild -TargetDir $signedBinaryDirectory -ExpectedSignerThumbprint $approvedThumbprint
```

This checks Windows trust, the exact signer, the timestamp and the Microsoft runtime files, before and after packing. It never signs a file itself. Keep private keys out of this repository, command lines and release files.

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

SignTool's `/sha1` identifies the certificate by thumbprint. The file and timestamp digests use SHA-256. Run the official packaging command above with the reviewed version. Recheck the resulting ZIP on a clean Windows system, record the new hashes and repeat the application smoke tests.

## Versioning

The packaging script builds the version into the executable. When building separately for `-SkipBuild`, set the `FFINDER_VERSION` environment variable to the same version first. A mismatch is rejected. The app tells users about a release only when GitHub marks it as the latest release and its tag is a semantic version such as `v0.4.0`.

Versions follow semantic versioning. Before 1.0, a new minor version can change stored data or the protocol. The release notes say so.

The MSI needs its own number. For the final release `x.y.z` its third part is `256 × z + 255`, so 0.8.0 becomes `0.8.255`. See [installer readiness](45_installer_readiness.md).
