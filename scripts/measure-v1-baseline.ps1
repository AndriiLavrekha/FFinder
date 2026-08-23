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

function ConvertTo-WindowsProcessArgument {
    param([AllowEmptyString()][string]$Argument)

    $builder = New-Object System.Text.StringBuilder
    [void]$builder.Append('"')
    $backslashCount = 0

    foreach ($character in $Argument.ToCharArray()) {
        if ($character -eq '\') {
            $backslashCount++
            continue
        }

        if ($character -eq '"') {
            for ($index = 0; $index -lt (($backslashCount * 2) + 1); $index++) {
                [void]$builder.Append('\')
            }
            [void]$builder.Append('"')
            $backslashCount = 0
            continue
        }

        for ($index = 0; $index -lt $backslashCount; $index++) {
            [void]$builder.Append('\')
        }
        $backslashCount = 0
        [void]$builder.Append($character)
    }

    for ($index = 0; $index -lt ($backslashCount * 2); $index++) {
        [void]$builder.Append('\')
    }
    [void]$builder.Append('"')
    $builder.ToString()
}

function Get-ProcessPeakWorkingSet {
    param([int[]]$ProcessIds)

    $workingSetBytes = @()
    foreach ($processId in $ProcessIds) {
        try {
            $process = Get-Process -Id $processId -ErrorAction Stop
            if ($process.PeakWorkingSet64 -ge 0) {
                $workingSetBytes += [double]$process.PeakWorkingSet64
            }
        }
        catch {
        }
    }

    if ($workingSetBytes.Count -eq 0) {
        return [ordered]@{
            status = "skipped"
            unit = "MiB"
            sample_count = 0
            skip_reason = "No active process peak working-set values were available."
        }
    }

    return [ordered]@{
        status = "measured"
        unit = "MiB"
        sample_count = $workingSetBytes.Count
        peak_mib = [math]::Round((($workingSetBytes | Measure-Object -Maximum).Maximum / 1MB), 3)
    }
}

function Invoke-ProcessObservation {
    param(
        [string]$ExecutablePath,
        [string[]]$Arguments
    )

    $startInfo = New-Object System.Diagnostics.ProcessStartInfo
    $startInfo.FileName = $ExecutablePath
    $startInfo.UseShellExecute = $false
    $startInfo.CreateNoWindow = $true
    $startInfo.RedirectStandardError = $true
    $startInfo.Arguments = [string]::Join(" ", @($Arguments | ForEach-Object { ConvertTo-WindowsProcessArgument -Argument $_ }))

    $process = New-Object System.Diagnostics.Process
    $process.StartInfo = $startInfo
    $stopwatch = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        [void]$process.Start()
        $stderrTask = $process.StandardError.ReadToEndAsync()
        $peakSamplesMiB = @()
        while (-not $process.HasExited) {
            $memorySample = Get-ProcessPeakWorkingSet -ProcessIds @($process.Id)
            if ($memorySample.status -eq "measured") {
                $peakSamplesMiB += [double]$memorySample.peak_mib
            }
            [void]$process.WaitForExit(10)
        }
        $process.WaitForExit()
        $stopwatch.Stop()
        $stderr = $stderrTask.Result
        if ($stderr.Length -gt 4096) {
            $stderr = $stderr.Substring(0, 4096)
        }

        return [ordered]@{
            duration_ms = [math]::Round($stopwatch.Elapsed.TotalMilliseconds, 3)
            exit_code = $process.ExitCode
            stderr = $stderr
            peak_samples_mib = $peakSamplesMiB
        }
    }
    catch {
        $stopwatch.Stop()
        return [ordered]@{
            duration_ms = [math]::Round($stopwatch.Elapsed.TotalMilliseconds, 3)
            exit_code = $null
            stderr = $_.Exception.Message.Substring(0, [math]::Min($_.Exception.Message.Length, 4096))
            peak_samples_mib = @()
        }
    }
    finally {
        $process.Dispose()
    }
}

function Measure-ProcessSamples {
    param(
        [string]$ExecutablePath,
        [string[]]$Arguments,
        [int]$SampleCount
    )

    if ($SampleCount -lt 1) {
        throw "SampleCount must be at least one."
    }

    $samplesMs = @()
    $memorySamplesMiB = @()
    for ($sampleIndex = 0; $sampleIndex -lt $SampleCount; $sampleIndex++) {
        $observation = Invoke-ProcessObservation -ExecutablePath $ExecutablePath -Arguments $Arguments
        $memorySamplesMiB += @($observation.peak_samples_mib)
        if ($observation.exit_code -ne 0) {
            return [ordered]@{
                status = "failed"
                unit = "milliseconds"
                sample_count = $samplesMs.Count
                samples_ms = $samplesMs
                failed_observation = [ordered]@{
                    exit_code = $observation.exit_code
                    stderr = $observation.stderr
                }
                memory_samples_mib = $memorySamplesMiB
            }
        }
        $samplesMs += [double]$observation.duration_ms
    }

    $sortedSamplesMs = @($samplesMs | Sort-Object)
    $middleIndex = [int]($sortedSamplesMs.Count / 2)
    $medianMs = if (($sortedSamplesMs.Count % 2) -eq 1) {
        $sortedSamplesMs[$middleIndex]
    }
    else {
        ($sortedSamplesMs[$middleIndex - 1] + $sortedSamplesMs[$middleIndex]) / 2
    }

    return [ordered]@{
        status = "measured"
        unit = "milliseconds"
        sample_count = $samplesMs.Count
        samples_ms = $samplesMs
        min_ms = $sortedSamplesMs[0]
        median_ms = $medianMs
        max_ms = $sortedSamplesMs[-1]
        memory_samples_mib = $memorySamplesMiB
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

if ($FfinderExePath) {
    $FfinderExePath = Resolve-RepoPath $FfinderExePath
    if (-not (Test-Path -LiteralPath $FfinderExePath -PathType Leaf)) {
        throw "ffinder executable was not found: $FfinderExePath"
    }
}

if ($RegressionReportPath) {
    $RegressionReportPath = Resolve-RepoPath $RegressionReportPath
    if (-not (Test-Path -LiteralPath $RegressionReportPath -PathType Leaf)) {
        throw "RegressionReportPath was not found: $RegressionReportPath"
    }
    $regressionJsonText = Get-Content -LiteralPath $RegressionReportPath -Raw
    $captureMode = "provided-regression-report"
}
else {
    $regressionJsonText = Invoke-V1RegressionJson -ExePath $FfinderExePath
    $captureMode = "live-v1-regression-cli"
}

$regressionReport = $regressionJsonText | ConvertFrom-Json
$measuredAtUtc = [DateTime]::UtcNow.ToString("o")
$totalMemoryBytes = Get-OptionalCimValue -ClassName "Win32_ComputerSystem" -PropertyName "TotalPhysicalMemory"
$totalMemoryMiB = if ($totalMemoryBytes) { [math]::Round(([double]$totalMemoryBytes / 1MB), 0) } else { $null }
$measurementWorkload = if ($WorkloadDir) { Resolve-RepoPath $WorkloadDir } else { $null }
$measurementSkipReason = "No executable was supplied; measurements were skipped."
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

if ($FfinderExePath) {
    $startupMeasurement = Measure-ProcessSamples -ExecutablePath $FfinderExePath -Arguments @("status", "--output", "json") -SampleCount $StartupSamples
    $queryMeasurement = Measure-ProcessSamples -ExecutablePath $FfinderExePath -Arguments @("search", $QueryText, "--output", "json") -SampleCount $QuerySamples
    Add-Member -InputObject $startupMeasurement -MemberType NoteProperty -Name "workload" -Value $measurementWorkload
    Add-Member -InputObject $queryMeasurement -MemberType NoteProperty -Name "workload" -Value $measurementWorkload
    $measurements.startup = $startupMeasurement
    $measurements.query = $queryMeasurement

    $memorySamplesMiB = @($startupMeasurement.memory_samples_mib) + @($queryMeasurement.memory_samples_mib)
    if ($memorySamplesMiB.Count -gt 0) {
        $measurements.memory = [ordered]@{
            status = "measured"
            unit = "MiB"
            sample_count = $memorySamplesMiB.Count
            peak_mib = ($memorySamplesMiB | Measure-Object -Maximum).Maximum
            workload = $measurementWorkload
        }
    }
    else {
        $measurements.memory = [ordered]@{
            status = "skipped"
            unit = "MiB"
            sample_count = 0
            workload = $measurementWorkload
            skip_reason = "No active process peak working-set values were available."
        }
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
