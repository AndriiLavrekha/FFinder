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
    $middleIndex = [int][math]::Floor($sortedSamplesMs.Count / 2)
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

function New-MeasurementProbeFailure {
    param(
        [string]$WorkloadDir,
        [string]$Reason
    )

    return [ordered]@{
        status = "failed"
        unit = "ms"
        sample_count = 0
        workload = $WorkloadDir
        skip_reason = $Reason
    }
}

function ConvertTo-MeasurementProbeRecord {
    param(
        [object]$Phase,
        [string]$PhaseName,
        [string]$WorkloadDir
    )

    if ($null -eq $Phase) {
        return New-MeasurementProbeFailure -WorkloadDir $WorkloadDir -Reason "Measurement probe did not provide the $PhaseName phase."
    }

    $propertyNames = @($Phase.PSObject.Properties.Name)
    if ($propertyNames -notcontains "status") {
        return New-MeasurementProbeFailure -WorkloadDir $WorkloadDir -Reason "Measurement probe $PhaseName phase did not provide status."
    }

    $status = [string]$Phase.status
    if ($status -notin @("measured", "skipped", "failed")) {
        return New-MeasurementProbeFailure -WorkloadDir $WorkloadDir -Reason "Measurement probe $PhaseName phase has invalid status '$status'."
    }

    if ($status -eq "measured") {
        if ($propertyNames -notcontains "duration_ms" -or $Phase.duration_ms -isnot [ValueType] -or [double]$Phase.duration_ms -lt 0) {
            return New-MeasurementProbeFailure -WorkloadDir $WorkloadDir -Reason "Measurement probe $PhaseName phase must provide a nonnegative duration_ms."
        }
        if ($PhaseName -eq "indexing" -and ($propertyNames -notcontains "indexed_files" -or $Phase.indexed_files -isnot [ValueType] -or [double]$Phase.indexed_files -lt 0)) {
            return New-MeasurementProbeFailure -WorkloadDir $WorkloadDir -Reason "Measurement probe indexing phase must provide a nonnegative indexed_files count."
        }
        if ($PhaseName -eq "reconciliation" -and ($propertyNames -notcontains "outcome" -or -not ([string]$Phase.outcome).Trim())) {
            return New-MeasurementProbeFailure -WorkloadDir $WorkloadDir -Reason "Measurement probe reconciliation phase must provide a nonblank outcome."
        }
    }
    elseif ($status -in @("skipped", "failed") -and ($propertyNames -notcontains "skip_reason" -or -not ([string]$Phase.skip_reason).Trim())) {
        return New-MeasurementProbeFailure -WorkloadDir $WorkloadDir -Reason "Measurement probe $status $PhaseName phase must provide a skip_reason."
    }

    $record = [ordered]@{}
    foreach ($property in $Phase.PSObject.Properties) {
        $record[$property.Name] = $property.Value
    }
    $record.status = $status
    $record.unit = "ms"
    $record.sample_count = if ($status -eq "measured") { 1 } else { 0 }
    $record.workload = $WorkloadDir
    return $record
}

function Invoke-MeasurementProbe {
    param(
        [string]$ProbePath,
        [string]$WorkloadDir
    )

    if (-not (Test-Path -LiteralPath $WorkloadDir -PathType Container)) {
        throw "WorkloadDir was not found or is not a directory: $WorkloadDir"
    }
    if (-not (Test-Path -LiteralPath $ProbePath -PathType Leaf)) {
        throw "MeasurementProbePath was not found or is not a file: $ProbePath"
    }

    try {
        $probeOutput = @(& powershell.exe -NoProfile -ExecutionPolicy Bypass -File $ProbePath -WorkloadDir $WorkloadDir 2>&1)
        if ($LASTEXITCODE -ne 0) {
            throw "Measurement probe exited with code $LASTEXITCODE."
        }
        $probe = ($probeOutput -join "`n") | ConvertFrom-Json -ErrorAction Stop
        if ($probe -is [System.Array] -or $null -eq $probe -or $probe -isnot [PSCustomObject]) {
            throw "Measurement probe stdout must contain one JSON object."
        }
    }
    catch {
        $reason = "Measurement probe could not be parsed: $($_.Exception.Message)"
        return [ordered]@{
            indexing = New-MeasurementProbeFailure -WorkloadDir $WorkloadDir -Reason $reason
            reconciliation = New-MeasurementProbeFailure -WorkloadDir $WorkloadDir -Reason $reason
        }
    }

    return [ordered]@{
        indexing = ConvertTo-MeasurementProbeRecord -Phase $probe.indexing -PhaseName "indexing" -WorkloadDir $WorkloadDir
        reconciliation = ConvertTo-MeasurementProbeRecord -Phase $probe.reconciliation -PhaseName "reconciliation" -WorkloadDir $WorkloadDir
    }
}

function ConvertTo-MarkdownValue {
    param([object]$Value)

    if ($null -eq $Value) {
        return ""
    }
    if ($Value -is [System.Collections.IEnumerable] -and $Value -isnot [string]) {
        $Value = (@($Value) -join ", ")
    }
    return ([string]$Value).Replace("|", "\|").Replace("`r`n", "<br>").Replace("`n", "<br>")
}

function ConvertTo-MeasurementMarkdown {
    param(
        [string]$Title,
        [object]$Measurement
    )

    $lines = @("## $Title", "", "| Field | Value |", "| --- | --- |")
    if ($Measurement -is [System.Collections.IDictionary]) {
        foreach ($key in $Measurement.Keys) {
            $value = $Measurement[$key]
            if ($value -is [System.Collections.IDictionary]) {
                foreach ($nestedKey in $value.Keys) {
                    $lines += "| $key.$nestedKey | $(ConvertTo-MarkdownValue -Value $value[$nestedKey]) |"
                }
            }
            else {
                $lines += "| $key | $(ConvertTo-MarkdownValue -Value $value) |"
            }
        }
    }
    else {
        foreach ($property in $Measurement.PSObject.Properties) {
            $lines += "| $($property.Name) | $(ConvertTo-MarkdownValue -Value $property.Value) |"
        }
    }
    return $lines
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
$measurementProbePath = if ($MeasurementProbePath) { Resolve-RepoPath $MeasurementProbePath } else { $null }
$measurementSkipReason = "No executable was supplied; measurements were skipped."
$probeMeasurementSkipReason = "No measurement probe was supplied; indexing and reconciliation measurements were skipped."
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
        sample_count = 0
        workload = $measurementWorkload
        skip_reason = $probeMeasurementSkipReason
    }
    reconciliation = [ordered]@{
        status = "skipped"
        unit = "ms"
        sample_count = 0
        workload = $measurementWorkload
        skip_reason = $probeMeasurementSkipReason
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

if ($measurementProbePath) {
    if (-not $measurementWorkload) {
        throw "WorkloadDir is required when MeasurementProbePath is supplied."
    }
    $probeMeasurements = Invoke-MeasurementProbe -ProbePath $measurementProbePath -WorkloadDir $measurementWorkload
    $measurements.indexing = $probeMeasurements.indexing
    $measurements.reconciliation = $probeMeasurements.reconciliation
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
    "| Memory MiB | $($baseline.total_memory_mib) |"
)
$markdown += ""
$markdown += ConvertTo-MeasurementMarkdown -Title "Startup" -Measurement $baseline.measurements.startup
$markdown += ""
$markdown += ConvertTo-MeasurementMarkdown -Title "Query" -Measurement $baseline.measurements.query
$markdown += ""
$markdown += ConvertTo-MeasurementMarkdown -Title "Memory" -Measurement $baseline.measurements.memory
$markdown += ""
$markdown += ConvertTo-MeasurementMarkdown -Title "Indexing" -Measurement $baseline.measurements.indexing
$markdown += ""
$markdown += ConvertTo-MeasurementMarkdown -Title "Reconciliation" -Measurement $baseline.measurements.reconciliation
$markdown += ""
$markdown += 'The embedded regression report is stored in `v1-baseline.json`.'

Set-Content -LiteralPath $markdownPath -Value ($markdown -join "`n") -NoNewline

Write-Host "baseline_json=$jsonPath"
Write-Host "baseline_markdown=$markdownPath"
