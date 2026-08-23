[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$HardwareName,

    [string]$OutputDir = "artifacts/v1-baseline",

    [string]$RegressionReportPath,

    [string]$FfinderExePath,

    [string]$TargetDir = "target/v1-baseline-msvc",

    [string]$WorkloadDir,

    [string]$MeasurementProbePath,

    [int]$StartupSamples = 3,

    [int]$QuerySamples = 5,

    [string]$QueryText = "*"
)

$ErrorActionPreference = "Stop"

$env:RUSTC = (& rustup which rustc).Trim()
$env:RUSTDOC = (& rustup which rustdoc).Trim()

if (-not $env:RUSTC -or -not $env:RUSTDOC) {
    throw "rustup did not resolve the Rust compiler and documentation tool paths."
}

function Resolve-RepoPath {
    param([string]$Path)

    $repoRoot = Split-Path -Parent $PSScriptRoot
    if ([System.IO.Path]::IsPathRooted($Path)) {
        return $Path
    }
    Join-Path $repoRoot $Path
}

function Get-OptionalCimValue {
    param(
        [string]$ClassName,
        [string]$PropertyName
    )

    try {
        $instance = Get-CimInstance -ClassName $ClassName -ErrorAction Stop | Select-Object -First 1
        if ($null -eq $instance) {
            return $null
        }
        return $instance.$PropertyName
    }
    catch {
        return $null
    }
}

function Invoke-V1RegressionJson {
    param([string]$ExePath)

    if ($ExePath) {
        if (-not (Test-Path -LiteralPath $ExePath -PathType Leaf)) {
            throw "ffinder executable was not found: $ExePath"
        }
        $output = & $ExePath v1-regression check --output json
        if ($LASTEXITCODE -ne 0) {
            throw "ffinder v1-regression check failed with exit code $LASTEXITCODE"
        }
        return ($output -join "`n")
    }

    $repoRoot = Split-Path -Parent $PSScriptRoot
    Push-Location $repoRoot
    try {
        $output = & rustup run stable cargo run -p ffinder-cli -- v1-regression check --output json
        if ($LASTEXITCODE -ne 0) {
            throw "cargo-run v1-regression check failed with exit code $LASTEXITCODE"
        }
        return ($output -join "`n")
    }
    finally {
        Pop-Location
    }
}

$HardwareName = $HardwareName.Trim()
if (-not $HardwareName) {
    throw "HardwareName must not be blank."
}

$OutputDir = Resolve-RepoPath $OutputDir
$env:CARGO_TARGET_DIR = Resolve-RepoPath $TargetDir
New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null

if ($RegressionReportPath) {
    $RegressionReportPath = Resolve-RepoPath $RegressionReportPath
    if (-not (Test-Path -LiteralPath $RegressionReportPath -PathType Leaf)) {
        throw "RegressionReportPath was not found: $RegressionReportPath"
    }
    $regressionJsonText = Get-Content -LiteralPath $RegressionReportPath -Raw
    $captureMode = "provided-regression-report"
}
else {
    if ($FfinderExePath) {
        $FfinderExePath = Resolve-RepoPath $FfinderExePath
    }
    $regressionJsonText = Invoke-V1RegressionJson -ExePath $FfinderExePath
    $captureMode = "live-v1-regression-cli"
}

$regressionReport = $regressionJsonText | ConvertFrom-Json
$measuredAtUtc = [DateTime]::UtcNow.ToString("o")
$totalMemoryBytes = Get-OptionalCimValue -ClassName "Win32_ComputerSystem" -PropertyName "TotalPhysicalMemory"
$totalMemoryMiB = if ($totalMemoryBytes) { [math]::Round(([double]$totalMemoryBytes / 1MB), 0) } else { $null }
$measurementWorkload = if ($WorkloadDir) { Resolve-RepoPath $WorkloadDir } else { $null }
$measurementSkipReason = "measurement timing deferred to Task 2"
$measurements = [ordered]@{
    startup = [ordered]@{
        status = "skipped"
        unit = "ms"
        sample_count = $StartupSamples
        workload = $measurementWorkload
        skip_reason = $measurementSkipReason
    }
    query = [ordered]@{
        status = "skipped"
        unit = "ms"
        sample_count = $QuerySamples
        workload = $measurementWorkload
        skip_reason = $measurementSkipReason
    }
    memory = [ordered]@{
        status = "skipped"
        unit = "bytes"
        sample_count = 1
        workload = $measurementWorkload
        skip_reason = $measurementSkipReason
    }
    indexing = [ordered]@{
        status = "skipped"
        unit = "ms"
        sample_count = 1
        workload = $measurementWorkload
        skip_reason = $measurementSkipReason
    }
    reconciliation = [ordered]@{
        status = "skipped"
        unit = "ms"
        sample_count = 1
        workload = $measurementWorkload
        skip_reason = $measurementSkipReason
    }
}

$baseline = [ordered]@{
    schema = "ffinder-v1-baseline-v1"
    measured_at_utc = $measuredAtUtc
    hardware_name = $HardwareName
    capture_mode = $captureMode
    os_caption = Get-OptionalCimValue -ClassName "Win32_OperatingSystem" -PropertyName "Caption"
    os_version = Get-OptionalCimValue -ClassName "Win32_OperatingSystem" -PropertyName "Version"
    cpu_name = Get-OptionalCimValue -ClassName "Win32_Processor" -PropertyName "Name"
    total_memory_mib = $totalMemoryMiB
    measurements = $measurements
    regression_report = $regressionReport
}

$jsonPath = Join-Path $OutputDir "v1-baseline.json"
$markdownPath = Join-Path $OutputDir "v1-baseline.md"

($baseline | ConvertTo-Json -Depth 16) | Set-Content -LiteralPath $jsonPath -NoNewline

$markdown = @(
    "# V1 Baseline Capture",
    "",
    "| Field | Value |",
    "| --- | --- |",
    "| Hardware | $HardwareName |",
    "| Captured UTC | $measuredAtUtc |",
    "| Capture mode | $captureMode |",
    "| OS | $($baseline.os_caption) $($baseline.os_version) |",
    "| CPU | $($baseline.cpu_name) |",
    "| Memory MiB | $($baseline.total_memory_mib) |",
    "",
    'The embedded regression report is stored in `v1-baseline.json`.'
)

Set-Content -LiteralPath $markdownPath -Value ($markdown -join "`n") -NoNewline

Write-Host "baseline_json=$jsonPath"
Write-Host "baseline_markdown=$markdownPath"
