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
    & rustup run stable cargo build --release -p ffinder-cli -p ffinder-gui -p ffinder-service-host
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
}

if (-not $NoMsi) {
    throw "MSI packaging is not implemented yet because FFinder does not have an installer project or production Service Control Manager lifecycle. Pass -NoMsi for the portable alpha package."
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
Copy-RequiredFile -Source (Join-Path $TargetDir "ffinder-gui.exe") -Destination (Join-Path $packageRoot "bin/ffinder-gui.exe")
Copy-RequiredFile -Source (Join-Path $TargetDir "ffinder-service-host.exe") -Destination (Join-Path $packageRoot "bin/ffinder-service-host.exe")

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

$metadata = @(
    "name=FFinder",
    "version=$Version",
    "target=windows-x64",
    "package=portable-zip",
    "signing=unsigned",
    "msi=not-built",
    "service-host=included",
    "service-installer=not-included",
    "msvc-runtime=bundled-in-bin",
    "telemetry=none"
)
Set-Content -LiteralPath (Join-Path $packageRoot "RELEASE-METADATA.txt") -Value ($metadata -join "`n") -NoNewline
Set-Content -LiteralPath $metadataPath -Value ($metadata -join "`n") -NoNewline

Compress-Archive -LiteralPath $packageRoot -DestinationPath $zipPath -Force
Write-Sha256Sums -ArtifactPaths @($zipPath) -Destination $sumsPath

Write-Host "portable_zip=$zipPath"
Write-Host "checksums=$sumsPath"
Write-Host "metadata=$metadataPath"
