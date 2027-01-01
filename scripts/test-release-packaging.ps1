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
        & $packageScript -Version $Version -TargetDir $fakeTarget -OutputDir $invalidOut -SkipBuild -Official
    } catch { $rejected = $_.Exception.Message -match "ExpectedSignerThumbprint" }
    Assert-True ($rejected -and -not (Test-Path -LiteralPath $invalidOut)) "An official package requires a publisher pin."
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

    $otherTarget = Join-Path $tempRoot "other-version"
    New-Item -ItemType Directory -Path $otherTarget -Force | Out-Null
    Copy-Item -LiteralPath (Join-Path $env:SystemRoot "System32/curl.exe") -Destination (Join-Path $otherTarget "ffinder.exe")
    $rejected = $false
    try {
        & $packageScript -Version $Version -TargetDir $otherTarget -OutputDir $invalidOut -SkipBuild
    } catch { $rejected = $_.Exception.Message -match "was built as version" }
    Assert-True ($rejected -and -not (Test-Path -LiteralPath $invalidOut)) "An executable built for another version must be rejected."

    $privateTarget = Join-Path $tempRoot "private-path"
    New-Item -ItemType Directory -Path $privateTarget -Force | Out-Null
    Set-Content -LiteralPath (Join-Path $privateTarget "ffinder.exe") -Value "fake $($HOME.ToUpperInvariant())\.cargo\registry\lib.rs" -NoNewline
    $rejected = $false
    try {
        & $packageScript -Version $Version -TargetDir $privateTarget -OutputDir $invalidOut -SkipBuild
    } catch { $rejected = $_.Exception.Message -match "home folder" }
    Assert-True ($rejected -and -not (Test-Path -LiteralPath $invalidOut)) "An executable that names the builder's home folder must be rejected."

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

    $policy = Get-Content -LiteralPath (Join-Path $packageRoot 'SECURITY.md') -Raw
    Assert-True ($policy -match 'current Windows account' -and $policy -notmatch 'system-wide metadata mode') "Packaged policy must describe per-user indexing."
    Assert-True ($metadata -match 'channel=private-preview') "Default packages must be marked private."
    # Use a signed dependency only to test signature validation, never as the publisher identity.
    . (Join-Path $PSScriptRoot 'publisher-signature.ps1')
    $signed = Get-AuthenticodeSignature -LiteralPath (Join-Path $packageRoot 'bin/vcruntime140.dll')
    $testPin = $signed.SignerCertificate.Thumbprint
    Assert-PublisherSignature -Signature $signed -Thumbprint $testPin
    $rejected = $false
    try { Assert-PublisherSignature -Signature $signed -Thumbprint ('A' * 40) }
    catch { $rejected = $_.Exception.Message -match 'signature' }
    Assert-True $rejected "A trusted signature with a different signer must fail."
    $noTimestamp = [pscustomobject]@{Status=$signed.Status; SignatureType=$signed.SignatureType; SignerCertificate=$signed.SignerCertificate; TimeStamperCertificate=$null}
    $rejected = $false
    try { Assert-PublisherSignature -Signature $noTimestamp -Thumbprint $testPin }
    catch { $rejected = $_.Exception.Message -match 'signature' }
    Assert-True $rejected "A missing timestamp must fail."

    # Compare every staged file with the extracted ZIP, including metadata.
    $sourceTree = Join-Path $outDir "staging/FFinder-$Version-windows-x64"
    $staged = @(Get-ChildItem -LiteralPath $sourceTree -Recurse -File)
    Assert-True ($staged.Count -eq @(Get-ChildItem -LiteralPath $packageRoot -Recurse -File).Count) "Unexpected ZIP file count."
    foreach ($file in $staged) {
        $relative = $file.FullName.Substring($sourceTree.Length + 1)
        $copy = Join-Path $packageRoot $relative
        Assert-FileExists $copy
        Assert-True ((Get-FileHash -LiteralPath $copy).Hash -eq (Get-FileHash -LiteralPath $file.FullName).Hash) "ZIP mismatch for $relative."
    }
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
    Assert-FileExists (Join-Path $packageRoot "LICENSE-MIT")
    Assert-FileExists (Join-Path $packageRoot "LICENSE-APACHE")
    Assert-FileExists (Join-Path $packageRoot "NOTICE")
    Assert-FileExists (Join-Path $packageRoot "RUST-LIBRARY-LICENSES.html")
    $thirdParty = Get-Content -LiteralPath (Join-Path $packageRoot "THIRD-PARTY-LICENSES.txt") -Raw
    foreach ($needed in 'egui 0.', 'serde_derive 1.', 'SIL OPEN FONT LICENSE', 'UBUNTU FONT LICENCE', 'BITSTREAM VERA LICENSE', 'Mozilla Public License', 'UNICODE LICENSE V3', 'The Chromium Authors', 'END OF TERMS AND CONDITIONS') {
        Assert-True ($thirdParty.Contains($needed)) "Third-party licenses miss: $needed"
    }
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

    # Exercise invalid version handling even without WiX. No rejected request
    # should stage files or disturb a prior package.
    foreach ($invalid in '1.0.0-private-preview.0','1.0.0-private-preview.255','1.0.0-rc.1','1.0.256','256.0.1','0.0.1+build') {
        $rejected = $false
        try {
            & $packageScript -Version $invalid -TargetDir $fakeTarget -OutputDir $invalidOut -SkipBuild -TestMsi
        } catch { $rejected = $_.Exception.Message -match 'MSI version' }
        Assert-True ($rejected -and -not (Test-Path -LiteralPath $invalidOut)) "Unsupported MSI version accepted: $invalid"
    }
    if (-not (Get-Command wix -ErrorAction SilentlyContinue)) {
        Write-Host "SKIPPED: install WiX 5 to validate the local MSI fixture."
    } else {
        $inspectScript = Join-Path $PSScriptRoot "inspect-msi-database.ps1"
        $cases = [ordered]@{
            '0.0.0-test' = '0.0.0'
            '0.0.0-private-preview.15' = '0.0.15'
            '0.0.0-private-preview.16' = '0.0.16'
            '0.0.0-private-preview.17' = '0.0.17'
            '0.0.0-private-preview.18' = '0.0.18'
            '0.0.0' = '0.0.255'
            '0.0.1-private-preview.1' = '0.0.257'
            '255.255.255' = '255.255.65535'
        }
        foreach ($label in $cases.Keys) {
            $numeric = $cases[$label]
            $msiOutDir = Join-Path $tempRoot "msi-$label"
            & $packageScript -Version $label -TargetDir $fakeTarget -OutputDir $msiOutDir -SkipBuild -TestMsi
            Assert-True ($LASTEXITCODE -eq 0) "Packaging failed for $label."
            $name = "FFinder-$label-windows-x64.msi"
            $msiPath = Join-Path $msiOutDir $name
            Assert-FileExists $msiPath
            $digest = (Get-FileHash -LiteralPath $msiPath -Algorithm SHA256).Hash.ToLowerInvariant()
            $sums = Get-Content -LiteralPath (Join-Path $msiOutDir "SHA256SUMS.txt")
            Assert-True ($sums -contains "$digest  $name") "Incorrect MSI digest."
            $metadata = Get-Content -LiteralPath (Join-Path $msiOutDir "RELEASE-METADATA.txt")
            foreach ($line in 'msi=built','msi-purpose=local-test-only','msi-signing=unsigned','service-installer=not-included',"msi-product-version=$numeric") {
                Assert-True ($metadata -contains $line) "Missing MSI metadata $line."
            }
            # The child process releases every MSI COM handle on exit.
            & powershell.exe -NoProfile -File $inspectScript -MsiPath $msiPath -ExpectedVersion $numeric
            Assert-True ($LASTEXITCODE -eq 0) "MSI database validation failed for $label."
        }
        $rejected = $false
        try {
            & $packageScript -Version $label -TargetDir $fakeTarget -OutputDir $msiOutDir -SkipBuild
        } catch { $rejected = $_.Exception.Message -match "test MSI already exists" }
        Assert-True $rejected "A ZIP-only build must reject a colliding test installer."
        Assert-FileExists $msiPath
        $releaseOut = Join-Path $tempRoot "release-msi"
        & $packageScript -Version "0.4.0" -TargetDir $fakeTarget -OutputDir $releaseOut -SkipBuild -ReleaseMsi
        Assert-FileExists (Join-Path $releaseOut "FFinder-0.4.0-windows-x64.msi")
        Assert-True ((Get-Content -LiteralPath (Join-Path $releaseOut "RELEASE-METADATA.txt")) -contains 'msi-purpose=release') "A release MSI must be labelled."

        # Exercise only the non-installing path, including reversed version rejection.
        $before = Join-Path $tempRoot 'msi-0.0.0-private-preview.16'
        $after = Join-Path $tempRoot 'msi-0.0.0-private-preview.17'
        $preflight = Join-Path $PSScriptRoot 'test-msi-lifecycle.ps1'
        & $preflight -Before $before -After $after
        $rejected = $false
        try {
            & $preflight -Before $before -After $after -ExerciseRecovery
        } catch { $rejected = $_.Exception.Message -match "two distinct executable builds" }
        Assert-True $rejected "Recovery testing accepted two identical executables."
        $rejected = $false
        try {
            & $preflight -Before $after -After $before
        } catch { $rejected = $_.Exception.Message -match "second installer must be newer" }
        Assert-True $rejected "Lifecycle preflight accepted a reversed pair."
        $testMsi = Join-Path $before 'FFinder-0.0.0-private-preview.16-windows-x64.msi'
        Add-Content -LiteralPath $testMsi -Value 'test-only checksum change'
        $rejected = $false
        try {
            & $preflight -Before $before -After $after
        } catch { $rejected = $_.Exception.Message -match "Checksum mismatch" }
        Assert-True $rejected "Lifecycle preflight accepted an altered MSI."
        Write-Host "msi assertions passed"
    }

    Write-Host "release packaging test passed"
}
finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
