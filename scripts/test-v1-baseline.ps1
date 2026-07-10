param()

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

$scriptPath = Join-Path $PSScriptRoot "measure-v1-baseline.ps1"
Assert-FileExists $scriptPath
$scriptContents = Get-Content -LiteralPath $scriptPath -Raw
Assert-True ($scriptContents -match '\$env:RUSTC\s*=\s*\(& rustup which rustc\)\.Trim\(\)') "measure-v1-baseline.ps1 must pin rustup's resolved RUSTC."
Assert-True ($scriptContents -match '\$env:RUSTDOC\s*=\s*\(& rustup which rustdoc\)\.Trim\(\)') "measure-v1-baseline.ps1 must pin rustup's resolved RUSTDOC."
Assert-True ($scriptContents -match '\[string\]\s*\$TargetDir\s*=\s*"target/v1-baseline-msvc"') "measure-v1-baseline.ps1 must default to an isolated MSVC target directory."
Assert-True ($scriptContents -match '\$env:CARGO_TARGET_DIR\s*=\s*Resolve-RepoPath\s+\$TargetDir') "measure-v1-baseline.ps1 must set CARGO_TARGET_DIR from TargetDir."

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("ffinder-v1-baseline-test-" + [System.Guid]::NewGuid().ToString("N"))
$reportPath = Join-Path $tempRoot "regression.json"
$outputDir = Join-Path $tempRoot "out"

try {
    New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null
    Set-Content -LiteralPath $reportPath -Value '{"status":"pass","gates":[{"name":"query-large","status":"pass"}]}' -NoNewline

    $failed = $false
    try {
        & $scriptPath -HardwareName "   " -RegressionReportPath $reportPath -OutputDir $outputDir
    }
    catch {
        $failed = $true
    }
    Assert-True $failed "measure-v1-baseline.ps1 must reject a blank hardware name."

    & $scriptPath -HardwareName "unit-test-hardware" -RegressionReportPath $reportPath -OutputDir $outputDir
    if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {
        throw "measure-v1-baseline.ps1 exited with $LASTEXITCODE"
    }

    $jsonPath = Join-Path $outputDir "v1-baseline.json"
    $markdownPath = Join-Path $outputDir "v1-baseline.md"
    Assert-FileExists $jsonPath
    Assert-FileExists $markdownPath

    $json = Get-Content -LiteralPath $jsonPath -Raw | ConvertFrom-Json
    Assert-True ($json.hardware_name -eq "unit-test-hardware") "JSON must record hardware name."
    Assert-True ($json.capture_mode -eq "provided-regression-report") "JSON must record provided report mode."
    Assert-True ($json.regression_report.status -eq "pass") "JSON must embed the regression report."

    $markdown = Get-Content -LiteralPath $markdownPath -Raw
    Assert-True ($markdown -match "unit-test-hardware") "Markdown must record hardware name."
    Assert-True ($markdown -match "provided-regression-report") "Markdown must record capture mode."
    Assert-True ($markdown -match [regex]::Escape('`v1-baseline.json`')) "Markdown must preserve the embedded JSON filename as inline code."

    Write-Host "v1 baseline capture test passed"
}
finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
