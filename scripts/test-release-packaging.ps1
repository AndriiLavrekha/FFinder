param(
    [string]$Version = "0.0.0-test"
)

$ErrorActionPreference = "Stop"

function Assert-True {
    param(
        [bool]$Condition,
        [string]$Message
    )

    if (-not $Condition) {
        throw $Message
    }
}

function Assert-FileExists {
    param([string]$Path)

    Assert-True (Test-Path -LiteralPath $Path -PathType Leaf) "Expected file to exist: $Path"
}

function Assert-FileNotExists {
    param([string]$Path)

    Assert-True (-not (Test-Path -LiteralPath $Path -PathType Leaf)) "Expected file to NOT exist: $Path"
}

$repoRoot = Split-Path -Parent $PSScriptRoot
$packageScript = Join-Path $PSScriptRoot "package-release.ps1"
Assert-FileExists $packageScript

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("ffinder-release-test-" + [System.Guid]::NewGuid().ToString("N"))
$fakeTarget = Join-Path $tempRoot "target-release"
$outDir = Join-Path $tempRoot "artifacts"
$extractDir = Join-Path $tempRoot "extract"

try {
    New-Item -ItemType Directory -Path $fakeTarget -Force | Out-Null
    Set-Content -LiteralPath (Join-Path $fakeTarget "ffinder.exe") -Value "fake unified binary" -NoNewline

    $invalidOut = Join-Path $tempRoot "rejected"
    $rejected = $false
    try {
        & $packageScript -Version "invalid version" -TargetDir $fakeTarget -OutputDir $invalidOut -SkipBuild
    } catch { $rejected = $true }
    Assert-True ($rejected -and -not (Test-Path -LiteralPath $invalidOut)) "Invalid versions must fail before staging."
    $rejected = $false
    try {
        & $packageScript -Version $Version -TargetDir $fakeTarget -OutputDir $invalidOut -SkipBuild -ExpectedSignerThumbprint ('A' * 40)
    } catch { $rejected = $_.Exception.Message -match "signature" }
    Assert-True ($rejected -and -not (Test-Path -LiteralPath $invalidOut)) "An unsigned executable must fail the signer gate before staging."

    & $packageScript -Version $Version -TargetDir $fakeTarget -OutputDir $outDir -SkipBuild
    if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {
        throw "package-release.ps1 exited with $LASTEXITCODE"
    }

    $zipName = "FFinder-$Version-windows-x64.zip"
    $zipPath = Join-Path $outDir $zipName
    $sumsPath = Join-Path $outDir "SHA256SUMS.txt"
    $metadataPath = Join-Path $outDir "RELEASE-METADATA.txt"

    Assert-FileExists $zipPath
    Assert-FileExists $sumsPath
    Assert-FileExists $metadataPath

    $sums = Get-Content -LiteralPath $sumsPath -Raw
    Assert-True ($sums -match [regex]::Escape($zipName)) "Checksum file must include the portable ZIP name."

    foreach ($artifact in @($zipPath,$metadataPath)) {
        $digest = (Get-FileHash -LiteralPath $artifact -Algorithm SHA256).Hash.ToLowerInvariant()
        $line = "$digest  $(Split-Path -Leaf $artifact)"
        Assert-True (($sums -split "\r?\n") -ccontains $line) "Missing or incorrect checksum for $artifact."
    }
    $metadata = Get-Content -LiteralPath $metadataPath -Raw
    Assert-True ($metadata -match "access=per-user") "Release must declare the per-user access model."
    Assert-FileNotExists (Join-Path $outDir "FFinder-$Version-windows-x64.msi")
    Assert-True ($metadata -match "signing=unsigned") "Release metadata must label unsigned artifacts."
    Assert-True ($metadata -match "msi=not-built") "Release metadata must label MSI as not built by default."
    Assert-True ($metadata -match "unified-binary=ffinder\.exe") "Release metadata must label the unified binary."
    Assert-True ($metadata -match "service-installer=not-included") "Release metadata must label service installation as not included."
    Assert-True ($metadata -match "msvc-runtime=bundled-in-bin") "Release metadata must label the bundled MSVC runtime."

    Expand-Archive -LiteralPath $zipPath -DestinationPath $extractDir -Force
    $packageRoot = Join-Path $extractDir "FFinder-$Version-windows-x64"

    Assert-FileExists (Join-Path $packageRoot "bin/ffinder.exe")
    Assert-FileNotExists (Join-Path $packageRoot "bin/ffinder-gui.exe")
    Assert-FileNotExists (Join-Path $packageRoot "bin/ffinder-service-host.exe")

    # Defense in depth: the pre-zip staging tree must match the archive.
    $stagingPackageRoot = Join-Path $outDir "staging/FFinder-$Version-windows-x64"
    Assert-FileExists (Join-Path $stagingPackageRoot "bin/ffinder.exe")
    Assert-FileNotExists (Join-Path $stagingPackageRoot "bin/ffinder-gui.exe")
    Assert-FileNotExists (Join-Path $stagingPackageRoot "bin/ffinder-service-host.exe")
    foreach ($runtimeFile in @(
        "vcruntime140.dll",
        "vcruntime140_1.dll",
        "msvcp140.dll",
        "msvcp140_1.dll",
        "msvcp140_2.dll",
        "concrt140.dll"
    )) {
        Assert-FileExists (Join-Path $packageRoot "bin/$runtimeFile")
    }
    Assert-FileExists (Join-Path $packageRoot "README.md")
    Assert-FileExists (Join-Path $packageRoot "LICENSE")
    Assert-FileExists (Join-Path $packageRoot "LICENSE-MIT")
    Assert-FileExists (Join-Path $packageRoot "LICENSE-APACHE")
    Assert-FileExists (Join-Path $packageRoot "NOTICE")
    Assert-FileExists (Join-Path $packageRoot "SECURITY.md")
    Assert-FileExists (Join-Path $packageRoot "docs/21_user_guide.md")
    Assert-FileExists (Join-Path $packageRoot "docs/22_admin_guide.md")
    Assert-FileExists (Join-Path $packageRoot "docs/23_troubleshooting.md")
    Assert-FileExists (Join-Path $packageRoot "docs/24_alpha_release_checklist.md")
    Assert-FileExists (Join-Path $packageRoot "docs/25_security_model.md")
    Assert-FileExists (Join-Path $packageRoot "docs/26_known_limitations.md")
    Assert-FileExists (Join-Path $packageRoot "RELEASE-NOTES-TEMPLATE.md")
    Assert-FileExists (Join-Path $packageRoot "RELEASE-METADATA.txt")

    $knownLimitations = Get-Content -LiteralPath (Join-Path $packageRoot "docs/26_known_limitations.md") -Raw
    Assert-True ($knownLimitations -match "unsigned") "Known limitations must mention unsigned artifacts."
    Assert-True ($knownLimitations -match "MSI") "Known limitations must mention MSI status."

    # ---- MSI installer ----
    # The experimental test fixture must emit a configurable .msi whose
    # database carries the install mechanics. Skip cleanly when the WiX CLI
    # is not installed so the ZIP assertions above still gate on any machine.
    $wix = Get-Command wix -ErrorAction SilentlyContinue
    if ($null -eq $wix) {
        Write-Host "SKIPPED: wix CLI not installed; MSI assertions not run (install with: dotnet tool install --global wix --version 5.0.2)"
    }
    else {
        $msiOutDir = Join-Path $tempRoot "artifacts-msi"
        & $packageScript -Version $Version -TargetDir $fakeTarget -OutputDir $msiOutDir -SkipBuild -TestMsi
        if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {
            throw "package-release.ps1 (MSI mode) exited with $LASTEXITCODE"
        }

        $msiPath = Join-Path $msiOutDir "FFinder-$Version-windows-x64.msi"
        Assert-FileExists $msiPath

        $msiSums = Get-Content -LiteralPath (Join-Path $msiOutDir "SHA256SUMS.txt") -Raw
        Assert-True ($msiSums -match [regex]::Escape("FFinder-$Version-windows-x64.msi")) "Checksum file must include the MSI."
        $msiMetadata = Get-Content -LiteralPath (Join-Path $msiOutDir "RELEASE-METADATA.txt") -Raw
        Assert-True ($msiMetadata -match "msi=built") "Release metadata must label the MSI as built."

        # Validate the MSI database in a child process so every WindowsInstaller
        # COM handle is released when it exits, leaving the .msi file unlocked
        # for cleanup regardless of RCW finalization timing in this process.
        $numericVersion = ($Version -split '-', 2)[0]
        $inspectScript = Join-Path $PSScriptRoot "inspect-msi-database.ps1"
        Assert-FileExists $inspectScript
        & powershell -NoProfile -ExecutionPolicy Bypass -File $inspectScript -MsiPath $msiPath -ExpectedVersion $numericVersion
        Assert-True ($LASTEXITCODE -eq 0) "MSI database validation failed (exit $LASTEXITCODE)."
        Write-Host "msi assertions passed"
    }

    Write-Host "release packaging test passed"
}
finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
