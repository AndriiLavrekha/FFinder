param(
    [Parameter(Mandatory = $true)]
    [string]$Version,

    [string]$TargetDir,

    [string]$OutputDir = "artifacts/release",

    [switch]$SkipBuild,

    [switch]$NoMsi
)

$ErrorActionPreference = "Stop"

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
    & rustup run stable cargo build --release -p ffinder-app
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
}

$packageName = "FFinder-$Version-windows-x64"
$stagingRoot = Join-Path $OutputDir "staging"
$packageRoot = Join-Path $stagingRoot $packageName
$zipPath = Join-Path $OutputDir "$packageName.zip"
$metadataPath = Join-Path $OutputDir "RELEASE-METADATA.txt"
$sumsPath = Join-Path $OutputDir "SHA256SUMS.txt"

if (Test-Path -LiteralPath $packageRoot) {
    Remove-Item -LiteralPath $packageRoot -Recurse -Force
}
if (Test-Path -LiteralPath $zipPath) {
    Remove-Item -LiteralPath $zipPath -Force
}

New-Item -ItemType Directory -Path (Join-Path $packageRoot "bin") -Force | Out-Null
New-Item -ItemType Directory -Path (Join-Path $packageRoot "docs") -Force | Out-Null

Copy-RequiredFile -Source (Join-Path $TargetDir "ffinder.exe") -Destination (Join-Path $packageRoot "bin/ffinder.exe")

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

foreach ($rootFile in @("README.md", "LICENSE", "LICENSE-MIT", "LICENSE-APACHE", "NOTICE", "SECURITY.md")) {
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

# ---- MSI installer (default; -NoMsi skips) ----
# Built from the fully staged package root before the ZIP is compressed and
# before the metadata file is written into the package.
$msiPath = Join-Path $OutputDir "$packageName.msi"
$msiBuilt = $false
if (-not $NoMsi) {
    $wix = Get-Command wix -ErrorAction SilentlyContinue
    if ($null -eq $wix) {
        throw @"
The WiX CLI ('wix') was not found, so the MSI installer cannot be built.
Install it and its extensions, then re-run:
  dotnet tool install --global wix --version 5.0.2
  wix extension add -g WixToolset.UI.wixext/5.0.2
  wix extension add -g WixToolset.Util.wixext/5.0.2
Pass -NoMsi to build the portable ZIP only.
"@
    }

    # ProductVersion must be numeric x.y.z; strip any prerelease suffix
    # (0.5.0-unified -> 0.5.0).
    $numericVersion = ($Version -split '-', 2)[0]
    if ($numericVersion -notmatch '^\d+\.\d+\.\d+$') {
        throw "Cannot derive a numeric MSI ProductVersion from '$Version'. Use a version whose leading segment is x.y.z."
    }

    if (Test-Path -LiteralPath $msiPath) {
        Remove-Item -LiteralPath $msiPath -Force
    }

    $installerDir = Join-Path $repoRoot "installer"
    & wix build `
        (Join-Path $installerDir "Package.wxs") `
        (Join-Path $installerDir "ConfigDlg.wxs") `
        -arch x64 `
        -d "Version=$numericVersion" `
        -d "StagingDir=$packageRoot" `
        -ext WixToolset.UI.wixext `
        -ext WixToolset.Util.wixext `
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
    "signing=unsigned",
    "msi=$(if ($msiBuilt) { 'built' } else { 'not-built' })",
    "unified-binary=ffinder.exe",
    "service-installer=$(if ($msiBuilt) { 'msi' } else { 'not-included' })",
    "msvc-runtime=bundled-in-bin",
    "telemetry=none"
)
Set-Content -LiteralPath (Join-Path $packageRoot "RELEASE-METADATA.txt") -Value ($metadata -join "`n") -NoNewline
Set-Content -LiteralPath $metadataPath -Value ($metadata -join "`n") -NoNewline

Compress-Archive -LiteralPath $packageRoot -DestinationPath $zipPath -Force

$checksumArtifacts = @($zipPath)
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
