param(
    [Parameter(Mandatory = $true)]
    [ValidateLength(5,96)]
    [ValidatePattern('\A[0-9]+\.[0-9]+\.[0-9]+(?:-[a-zA-Z0-9]+(?:[.-][a-zA-Z0-9]+)*)?(?:\+[a-zA-Z0-9]+(?:[.-][a-zA-Z0-9]+)*)?\z')]
    [string]$Version,

    [ValidatePattern('\A[0-9A-Fa-f]{40}\z')]
    [string]$ExpectedSignerThumbprint,

    [string]$TargetDir,

    [string]$OutputDir = "artifacts/release",

    [switch]$SkipBuild,

    [switch]$Official,
    [switch]$NoMsi,
    [switch]$TestMsi,
    [switch]$ReleaseMsi
)

$ErrorActionPreference = "Stop"
. (Join-Path $PSScriptRoot 'publisher-signature.ps1')
if ($Official -and (-not $ExpectedSignerThumbprint -or -not $SkipBuild -or $TestMsi -or $ReleaseMsi)) {
    throw "Official packaging requires a pre-signed executable, SkipBuild and ExpectedSignerThumbprint. Test MSIs are excluded."
}
if ($ReleaseMsi -and ($TestMsi -or $NoMsi)) {
    throw "ReleaseMsi cannot be combined with TestMsi or NoMsi."
}
$buildMsi = $TestMsi -or $ReleaseMsi
if ($TestMsi -and (-not $SkipBuild -or $NoMsi)) {
    throw "TestMsi requires SkipBuild and cannot be combined with NoMsi."
}

# Reserve the low byte of MSI's third field for release order. Never
# silently collapse an unknown prerelease into a final version.
if ($buildMsi) {
    if ($TestMsi -and -not $PSBoundParameters.ContainsKey('OutputDir')) {
        $OutputDir = "artifacts/msi-fixture"
    }
    if ($Version -cnotmatch '\A(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})\.(0|[1-9]\d{0,2})(?:-(private-preview\.([1-9]\d{0,2})|test))?\z') {
        throw "Unsupported MSI version. Use x.y.z, x.y.z-private-preview.N or x.y.z-test."
    }
    $major = [int]$Matches[1]
    $minor = [int]$Matches[2]
    $patch = [int]$Matches[3]
    $sequence = if ($Matches[4] -eq 'test') { 0 } elseif ($Matches[5]) { [int]$Matches[5] } else { 255 }
    if ($major -gt 255 -or $minor -gt 255 -or $patch -gt 255 -or ($Matches[5] -and $sequence -gt 254)) {
        throw "MSI version components must be 0..255 and preview numbers 1..254."
    }
    $build = $patch * 256 + $sequence
    $numericVersion = "$major.$minor.$build"
    # Stable identity on a same-version rebuild, new identity on upgrade.
    $productCode = '0FB39F8D-2AA7-4A33-A54F-87BA{0:X2}{1:X2}{2:X4}' -f $major,$minor,$build
}

function Copy-RequiredFile {
    param(
        [string]$Source,
        [string]$Destination
    )

    if (-not (Test-Path -LiteralPath $Source -PathType Leaf)) {
        throw "Required release input is missing: $Source"
    }

    $destinationParent = Split-Path -Parent $Destination
    if (-not (Test-Path -LiteralPath $destinationParent)) {
        New-Item -ItemType Directory -Path $destinationParent -Force | Out-Null
    }

    if ([IO.Path]::GetExtension($Source) -notin '.dll','.exe') {
        $text = [IO.File]::ReadAllText($Source)
        if ([string]::IsNullOrWhiteSpace($text) -or $text.Contains([char]0)) {
            throw "Release document is empty or contains NUL bytes: $Source"
        }
    }
    Copy-Item -LiteralPath $Source -Destination $Destination -Force
}

function Write-Sha256Sums {
    param(
        [string[]]$ArtifactPaths,
        [string]$Destination
    )

    $lines = foreach ($artifactPath in $ArtifactPaths) {
        $hash = Get-FileHash -LiteralPath $artifactPath -Algorithm SHA256
        "{0}  {1}" -f $hash.Hash.ToLowerInvariant(), (Split-Path -Leaf $artifactPath)
    }

    Set-Content -LiteralPath $Destination -Value ($lines -join "`n") -NoNewline
}

$repoRoot = Split-Path -Parent $PSScriptRoot
if (-not [System.IO.Path]::IsPathRooted($OutputDir)) {
    $OutputDir = Join-Path $repoRoot $OutputDir
}

if (-not $TargetDir) {
    $TargetDir = Join-Path $repoRoot "target/stable-msvc/release"
}
elseif (-not [System.IO.Path]::IsPathRooted($TargetDir)) {
    $TargetDir = Join-Path $repoRoot $TargetDir
}

if (-not $SkipBuild) {
    $env:RUSTC = (& rustup which rustc).Trim()
    $env:RUSTDOC = (& rustup which rustdoc).Trim()
    $env:CARGO_TARGET_DIR = Join-Path $repoRoot "target/stable-msvc"
    # The update notice compares this version with the latest release.
    $previousVersion = $env:FFINDER_VERSION
    $env:FFINDER_VERSION = $Version
    # Panic messages contain source paths of the libraries. Without this they
    # would publish the user name of the person who builds the release.
    $cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME ".cargo" }
    $previousFlags = $env:CARGO_ENCODED_RUSTFLAGS
    $env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$cargoHome=cargo"
    try {
        & rustup run stable cargo build --locked --release -p ffinder-app
    } finally {
        $env:FFINDER_VERSION = $previousVersion
        $env:CARGO_ENCODED_RUSTFLAGS = $previousFlags
    }
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
}

$executable = Join-Path $TargetDir "ffinder.exe"
$builtVersion = (Get-Item -LiteralPath $executable).VersionInfo.ProductVersion
if ($builtVersion -and $builtVersion -ne $Version) {
    throw "The executable was built as version $builtVersion, not $Version. Set FFINDER_VERSION when building."
}
$executableText = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($executable))
foreach ($privatePath in @($HOME, $HOME.Replace('\', '/'))) {
    if ($executableText.IndexOf($privatePath, [StringComparison]::OrdinalIgnoreCase) -ge 0) {
        throw "The executable contains the path of the builder's home folder. Build it with this script, without SkipBuild."
    }
}
$signature = Get-AuthenticodeSignature -LiteralPath $executable
$signing = "unsigned"
if ($ExpectedSignerThumbprint) {
    Assert-PublisherSignature -Signature $signature -Thumbprint $ExpectedSignerThumbprint
    $signing = "authenticode"
} elseif ($signature.Status -eq 'Valid') {
    $signing = "authenticode"
} elseif ($signature.SignerCertificate) {
    throw "Invalid executable signature. Refusing to stage this build."
}
$sourceHash = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash
$packageName = "FFinder-$Version-windows-x64"
$stagingRoot = Join-Path $OutputDir "staging"
$packageRoot = Join-Path $stagingRoot $packageName
$zipPath = Join-Path $OutputDir "$packageName.zip"
$metadataPath = Join-Path $OutputDir "RELEASE-METADATA.txt"
$sumsPath = Join-Path $OutputDir "SHA256SUMS.txt"

# A ZIP-only run must never silently leave a test installer beside its output.
$msiPath = Join-Path $OutputDir "$packageName.msi"
if (-not $buildMsi -and (Test-Path -LiteralPath $msiPath)) {
    throw "A test MSI already exists for this version. Use a separate ZIP output directory."
}

if (Test-Path -LiteralPath $packageRoot) {
    Remove-Item -LiteralPath $packageRoot -Recurse -Force
}
if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}

New-Item -ItemType Directory -Path (Join-Path $packageRoot "bin") -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $packageRoot "docs") -Force | Out-Null

$stagedExe = Join-Path $packageRoot "bin/ffinder.exe"
Copy-RequiredFile -Source $executable -Destination $stagedExe
if ((Get-FileHash -LiteralPath $stagedExe -Algorithm SHA256).Hash -ne $sourceHash) {
    throw "Executable changed during staging."
}
if ($ExpectedSignerThumbprint) {
    Assert-PublisherSignature -Signature (Get-AuthenticodeSignature -LiteralPath $stagedExe) -Thumbprint $ExpectedSignerThumbprint
}

$msvcRuntimeFiles = @(
    "vcruntime140.dll",
    "vcruntime140_1.dll",
    "msvcp140.dll",
    "msvcp140_1.dll",
    "msvcp140_2.dll",
    "concrt140.dll"
)
$runtimeSystemDirectory = [Environment]::SystemDirectory
if ([Environment]::Is64BitOperatingSystem -and -not [Environment]::Is64BitProcess) {
    $runtimeSystemDirectory = Join-Path $env:WINDIR "Sysnative"
}
foreach ($runtimeFile in $msvcRuntimeFiles) {
    Copy-RequiredFile -Source (Join-Path $runtimeSystemDirectory $runtimeFile) -Destination (Join-Path $packageRoot "bin/$runtimeFile")
}

foreach ($rootFile in @("README.md", "LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "SECURITY.md")) {
    Copy-RequiredFile -Source (Join-Path $repoRoot $rootFile) -Destination (Join-Path $packageRoot $rootFile)
}

foreach ($docFile in @(
    "18_cli_reference.md",
    "19_gui_mvp.md",
    "20_folder_indexing_fallback.md",
    "21_user_guide.md",
    "22_admin_guide.md",
    "23_troubleshooting.md",
    "24_alpha_release_checklist.md",
    "25_security_model.md",
    "26_known_limitations.md"
)) {
    Copy-RequiredFile -Source (Join-Path $repoRoot "docs/$docFile") -Destination (Join-Path $packageRoot "docs/$docFile")
}

Copy-RequiredFile -Source (Join-Path $repoRoot "docs/release-notes-template.md") -Destination (Join-Path $packageRoot "RELEASE-NOTES-TEMPLATE.md")

& (Join-Path $PSScriptRoot "write-third-party-licenses.ps1") -OutputDir $packageRoot

# ---- Per-user MSI, for releases or as a local database fixture ----
# Built from the fully staged package root before the ZIP is compressed and
# before the metadata file is written into the package.
$msiBuilt = $false
if ($buildMsi) {
    $wix = Get-Command wix -ErrorAction SilentlyContinue
    if ($null -eq $wix) {
        throw "WiX 5 is required to build the MSI."
    }

    if (Test-Path -LiteralPath $msiPath) {
        Remove-Item -LiteralPath $msiPath -Force
    }

    $installerDir = Join-Path $repoRoot "installer"
    & wix build `
        (Join-Path $installerDir "Package.wxs") `
        -arch x64 `
        -d "Version=$numericVersion" `
        -d "StagingDir=$packageRoot" `
        -d "ProductCode=$productCode" `
        -pdbtype none `
        -o $msiPath
    if ($LASTEXITCODE -ne 0) {
        throw "wix build failed with exit code $LASTEXITCODE"
    }
    $msiBuilt = $true
}

$metadata = @(
    "name=FFinder",
    "version=$Version",
    "target=windows-x64",
    "package=portable-zip",
    "access=per-user",
    "signing=$signing",
    "channel=$(if ($Official) { 'signed-candidate' } else { 'private-preview' })",
    "executable-sha256=$($sourceHash.ToLowerInvariant())",
    "msi=$(if ($msiBuilt) { 'built' } else { 'not-built' })",
    "unified-binary=ffinder.exe",
    "service-installer=not-included",
    "msvc-runtime=bundled-in-bin",
    "telemetry=none"
)
if ($ExpectedSignerThumbprint) {
    $metadata += "signer-thumbprint=$($ExpectedSignerThumbprint.ToUpperInvariant())"
}
if ($msiBuilt) {
    $metadata += "msi-purpose=$(if ($ReleaseMsi) { 'release' } else { 'local-test-only' })", "msi-product-version=$numericVersion", "msi-signing=unsigned"
}
Set-Content -LiteralPath (Join-Path $packageRoot "RELEASE-METADATA.txt") -Value ($metadata -join "`n") -NoNewline
Set-Content -LiteralPath $metadataPath -Value ($metadata -join "`n") -NoNewline

Compress-Archive -LiteralPath $packageRoot -DestinationPath $zipPath -Force

if ($ExpectedSignerThumbprint) {
    # Verify the exact payload delivered to users before producing checksums.
    $verifyRoot = Join-Path $stagingRoot ("verify-" + [guid]::NewGuid().ToString("N"))
    try {
        Expand-Archive -LiteralPath $zipPath -DestinationPath $verifyRoot
        $extracted = Join-Path $verifyRoot "$packageName/bin"
        $archivedExe = Join-Path $extracted 'ffinder.exe'
        if ((Get-FileHash -LiteralPath $archivedExe).Hash -ne $sourceHash) {
            throw "Archived executable differs from the signed source."
        }
        Assert-PublisherSignature -Signature (Get-AuthenticodeSignature -LiteralPath $archivedExe) -Thumbprint $ExpectedSignerThumbprint
        foreach ($file in $msvcRuntimeFiles) {
            $runtime = Get-AuthenticodeSignature -LiteralPath (Join-Path $extracted $file)
            if ($runtime.Status -ne 'Valid' -or $runtime.SignatureType -ne 'Authenticode' -or
                $null -eq $runtime.TimeStamperCertificate -or $runtime.SignerCertificate.Subject -notmatch '(^|, )O=Microsoft Corporation(,|$)') {
                throw "Invalid Microsoft runtime signature for $file."
            }
        }
    } catch {
        Remove-Item -LiteralPath $zipPath -Force
        throw
    } finally {
        if (Test-Path -LiteralPath $verifyRoot) {
            Remove-Item -LiteralPath $verifyRoot -Recurse -Force
        }
    }
}
$checksumArtifacts = @($zipPath, $metadataPath)
if ($msiBuilt) {
    $checksumArtifacts += $msiPath
}
Write-Sha256Sums -ArtifactPaths $checksumArtifacts -Destination $sumsPath

Write-Host "portable_zip=$zipPath"
if ($msiBuilt) {
    Write-Host "msi=$msiPath"
}
Write-Host "checksums=$sumsPath"
Write-Host "metadata=$metadataPath"
