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
Assert-True ($scriptContents -match '\[math\]::Floor\(\$sortedSamplesMs\.Count / 2\)') "median index must use floor division so three samples keep the middle value."
Assert-True ($scriptContents -match '\[string\]\s*\$WorkloadDir') "measure-v1-baseline.ps1 must expose WorkloadDir."
Assert-True ($scriptContents -match '\[string\]\s*\$MeasurementProbePath') "measure-v1-baseline.ps1 must expose MeasurementProbePath."
Assert-True ($scriptContents -match '\[int\]\s*\$StartupSamples\s*=\s*3') "measure-v1-baseline.ps1 must default StartupSamples to 3."
Assert-True ($scriptContents -match '\[int\]\s*\$QuerySamples\s*=\s*5') "measure-v1-baseline.ps1 must default QuerySamples to 5."
Assert-True ($scriptContents -match '\[string\]\s*\$QueryText\s*=\s*"\*"') "measure-v1-baseline.ps1 must default QueryText to *."
Assert-True (-not ($scriptContents -match [regex]::Escape("measurement timing deferred to Task 2"))) "measure-v1-baseline.ps1 must not claim measurement timing is deferred to Task 2."
Assert-True ($scriptContents -match [regex]::Escape("No executable was supplied; measurements were skipped.")) "measure-v1-baseline.ps1 must explain that measurements were skipped because no executable was supplied."

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("ffinder-v1-baseline-test-" + [System.Guid]::NewGuid().ToString("N"))
$reportPath = Join-Path $tempRoot "regression.json"
$outputDir = Join-Path $tempRoot "out"
$deterministicOutputDir = Join-Path $tempRoot "deterministic-out"
$measurementOutputDir = Join-Path $tempRoot "measurement-out"
$failedMeasurementOutputDir = Join-Path $tempRoot "failed-measurement-out"
$noProbeOutputDir = Join-Path $tempRoot "no-probe-out"
$invalidProbeOutputDir = Join-Path $tempRoot "invalid-probe-out"
$workloadDir = Join-Path $tempRoot "workload"
$probePath = Join-Path $tempRoot "measurement-probe.ps1"
$invalidProbePath = Join-Path $tempRoot "invalid-measurement-probe.ps1"
$fixturePath = Join-Path $tempRoot "measurement-fixture.exe"
$fixtureArgumentCapturePath = Join-Path $tempRoot "measurement-fixture-arguments.txt"
$fixtureStatePath = Join-Path $tempRoot "measurement-fixture-state.txt"
$queryText = 'query with whitespace, "quotes", and trailing\\'

try {
    New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null
    New-Item -ItemType Directory -Path $workloadDir -Force | Out-Null
    Set-Content -LiteralPath $reportPath -Value '{"status":"pass","gates":[{"name":"query-large","status":"pass"}]}' -NoNewline
    Set-Content -LiteralPath $probePath -Value @'
param([string]$WorkloadDir)

[ordered]@{
    indexing = [ordered]@{
        status = "measured"
        duration_ms = 12
        indexed_files = 4
    }
    reconciliation = [ordered]@{
        status = "measured"
        duration_ms = 7
        outcome = "fresh"
    }
} | ConvertTo-Json -Compress
'@ -NoNewline
    Set-Content -LiteralPath $invalidProbePath -Value @'
param([string]$WorkloadDir)

@{
    indexing = @{
        status = "measured"
        duration_ms = 12
        indexed_files = 4
    }
    reconciliation = @{
        status = "failed"
    }
} | ConvertTo-Json -Compress
'@ -NoNewline
    Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Text;

public static class MeasurementFixture
{
    public static int Main(string[] args)
    {
        var argumentCapturePath = Environment.GetEnvironmentVariable("FFINDER_FIXTURE_ARGUMENTS_PATH");
        if (!String.IsNullOrEmpty(argumentCapturePath))
        {
            using (var writer = new StreamWriter(argumentCapturePath, false, new UTF8Encoding(false)))
            {
                foreach (var argument in args)
                {
                    writer.WriteLine(Convert.ToBase64String(Encoding.UTF8.GetBytes(argument)));
                }
            }
        }

        if (args.Length == 3 && args[0] == "status" && args[1] == "--output" && args[2] == "json")
        {
            Console.Write("{\"status\":\"ok\"}");
            return 0;
        }

        var expectedQuery = Environment.GetEnvironmentVariable("FFINDER_FIXTURE_EXPECTED_QUERY");
        if (args.Length == 4 && args[0] == "search" && args[1] == expectedQuery && args[2] == "--output" && args[3] == "json")
        {
            var statePath = Environment.GetEnvironmentVariable("FFINDER_FIXTURE_STATE_PATH");
            var searchInvocationCount = 1;
            if (!String.IsNullOrEmpty(statePath) && File.Exists(statePath))
            {
                Int32.TryParse(File.ReadAllText(statePath), out searchInvocationCount);
                searchInvocationCount++;
            }
            if (!String.IsNullOrEmpty(statePath))
            {
                File.WriteAllText(statePath, searchInvocationCount.ToString());
            }

            var failureAtText = Environment.GetEnvironmentVariable("FFINDER_FIXTURE_FAIL_ON_SEARCH_AT");
            int failureAt;
            if (Int32.TryParse(failureAtText, out failureAt) && searchInvocationCount >= failureAt)
            {
                Console.Error.Write(new String('x', 5000));
                return 23;
            }

            Console.Write("{\"rows\":[],\"next_offset\":null}");
            return 0;
        }

        Console.Error.Write("unexpected argument vector");
        return 79;
    }
}
'@ -OutputAssembly $fixturePath -OutputType ConsoleApplication
    $env:FFINDER_FIXTURE_ARGUMENTS_PATH = $fixtureArgumentCapturePath
    $env:FFINDER_FIXTURE_EXPECTED_QUERY = $queryText
    $env:FFINDER_FIXTURE_STATE_PATH = $fixtureStatePath
    $env:FFINDER_FIXTURE_FAIL_ON_SEARCH_AT = $null

    $failed = $false
    try {
        & $scriptPath -HardwareName "   " -RegressionReportPath $reportPath -OutputDir $outputDir
    }
    catch {
        $failed = $true
    }
    Assert-True $failed "measure-v1-baseline.ps1 must reject a blank hardware name."

    & $scriptPath -HardwareName "unit-test-hardware" -RegressionReportPath $reportPath -OutputDir $outputDir -WorkloadDir $workloadDir -MeasurementProbePath $probePath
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
    foreach ($measurementName in @("startup", "query", "memory", "indexing", "reconciliation")) {
        $measurement = $json.measurements.$measurementName
        Assert-True ($null -ne $measurement) "JSON must include measurements.$measurementName."
        Assert-True ([bool]$measurement.status) "measurements.$measurementName must include status."
        Assert-True ([bool]$measurement.unit) "measurements.$measurementName must include unit."
    }
    $indexing = $json.measurements.indexing
    Assert-True ($indexing.status -eq "measured") "Probe-backed indexing must be measured."
    Assert-True ($indexing.duration_ms -eq 12) "Probe-backed indexing must retain duration_ms."
    Assert-True ($indexing.indexed_files -eq 4) "Probe-backed indexing must retain indexed_files."
    Assert-True ($indexing.workload -eq $workloadDir) "Probe-backed indexing must retain workload."
    $reconciliation = $json.measurements.reconciliation
    Assert-True ($reconciliation.status -eq "measured") "Probe-backed reconciliation must be measured."
    Assert-True ($reconciliation.duration_ms -eq 7) "Probe-backed reconciliation must retain duration_ms."
    Assert-True ($reconciliation.outcome -eq "fresh") "Probe-backed reconciliation must retain outcome."
    Assert-True ($reconciliation.workload -eq $workloadDir) "Probe-backed reconciliation must retain workload."

    & $scriptPath -HardwareName "unit-test-hardware" -RegressionReportPath $reportPath -OutputDir $noProbeOutputDir -WorkloadDir $workloadDir
    if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {
        throw "no-probe measure-v1-baseline.ps1 invocation exited with $LASTEXITCODE"
    }
    $noProbeJsonPath = Join-Path $noProbeOutputDir "v1-baseline.json"
    $noProbeJson = Get-Content -LiteralPath $noProbeJsonPath -Raw | ConvertFrom-Json
    foreach ($measurementName in @("indexing", "reconciliation")) {
        $measurement = $noProbeJson.measurements.$measurementName
        Assert-True ($measurement.status -eq "skipped") "Missing probe must skip measurements.$measurementName."
        Assert-True ($measurement.sample_count -eq 0) "An unattempted probe-less measurements.$measurementName record must have zero samples."
        Assert-True ([bool]$measurement.skip_reason) "Missing probe must provide measurements.$measurementName a skip reason."
    }

    & $scriptPath -HardwareName "unit-test-hardware" -RegressionReportPath $reportPath -OutputDir $invalidProbeOutputDir -WorkloadDir $workloadDir -MeasurementProbePath $invalidProbePath
    if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {
        throw "invalid-probe measure-v1-baseline.ps1 invocation exited with $LASTEXITCODE"
    }
    $invalidProbeJsonPath = Join-Path $invalidProbeOutputDir "v1-baseline.json"
    $invalidProbeJson = Get-Content -LiteralPath $invalidProbeJsonPath -Raw | ConvertFrom-Json
    $invalidReconciliation = $invalidProbeJson.measurements.reconciliation
    Assert-True ($invalidReconciliation.status -eq "failed") "An invalid probe phase must become a failed record."
    Assert-True ([bool]$invalidReconciliation.skip_reason) "An invalid probe phase must explain its failure."

    & $scriptPath -HardwareName "unit-test-hardware" -RegressionReportPath $reportPath -OutputDir $deterministicOutputDir
    if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {
        throw "deterministic measure-v1-baseline.ps1 invocation exited with $LASTEXITCODE"
    }
    $deterministicJsonPath = Join-Path $deterministicOutputDir "v1-baseline.json"
    $deterministicJson = Get-Content -LiteralPath $deterministicJsonPath -Raw | ConvertFrom-Json
    Assert-True (-not $deterministicJson.measurements.startup.workload) "Deterministic-only output must not require a workload."

    & $scriptPath -HardwareName "unit-test-hardware" -RegressionReportPath $reportPath -OutputDir $measurementOutputDir -FfinderExePath $fixturePath -WorkloadDir $workloadDir -StartupSamples 2 -QuerySamples 3 -QueryText $queryText
    if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {
        throw "measurement measure-v1-baseline.ps1 invocation exited with $LASTEXITCODE"
    }
    $measurementJsonPath = Join-Path $measurementOutputDir "v1-baseline.json"
    $measurementJson = Get-Content -LiteralPath $measurementJsonPath -Raw | ConvertFrom-Json
    foreach ($measurementName in @("startup", "query")) {
        $measurement = $measurementJson.measurements.$measurementName
        Assert-True ($measurement.status -eq "measured") "measurements.$measurementName must be measured when an executable is supplied."
        $expectedSampleCount = if ($measurementName -eq "startup") { 2 } else { 3 }
        Assert-True ($measurement.sample_count -eq $expectedSampleCount) "measurements.$measurementName must retain the requested sample count."
        Assert-True (@($measurement.samples_ms).Count -eq $expectedSampleCount) "measurements.$measurementName must retain every timing sample."
        foreach ($sample in @($measurement.samples_ms)) {
            Assert-True (($sample -is [ValueType]) -and ($sample -ge 0)) "measurements.$measurementName samples must be nonnegative numbers."
        }
    }
    $memory = $measurementJson.measurements.memory
    if ($memory.status -eq "measured") {
        Assert-True (($memory.peak_mib -is [ValueType]) -and ($memory.peak_mib -ge 0)) "Measured memory must include a nonnegative peak_mib."
    }
    else {
        Assert-True ($memory.status -eq "skipped") "Memory must be measured or explicitly skipped."
        Assert-True ([bool]$memory.skip_reason) "Skipped memory must include a reason."
    }
    foreach ($measurementName in @("indexing", "reconciliation")) {
        $measurement = $measurementJson.measurements.$measurementName
        Assert-True ($measurement.status -eq "skipped") "An executable without a probe must skip measurements.$measurementName."
        Assert-True ($measurement.sample_count -eq 0) "An executable without a probe must record zero samples for unattempted measurements.$measurementName."
        Assert-True ($measurement.skip_reason -eq "No measurement probe was supplied; indexing and reconciliation measurements were skipped.") "An executable without a probe must give measurements.$measurementName the explicit no-probe reason."
    }

    $capturedArguments = @(Get-Content -LiteralPath $fixtureArgumentCapturePath | ForEach-Object {
        [System.Text.Encoding]::UTF8.GetString([System.Convert]::FromBase64String($_))
    })
    $expectedArguments = @("search", $queryText, "--output", "json")
    Assert-True ($capturedArguments.Count -eq $expectedArguments.Count) "The query fixture must receive exactly four arguments."
    for ($argumentIndex = 0; $argumentIndex -lt $expectedArguments.Count; $argumentIndex++) {
        Assert-True ($capturedArguments[$argumentIndex] -ceq $expectedArguments[$argumentIndex]) "The query fixture must receive the exact search argument vector."
    }

    Remove-Item -LiteralPath $fixtureStatePath -Force -ErrorAction SilentlyContinue
    $env:FFINDER_FIXTURE_FAIL_ON_SEARCH_AT = "2"
    & $scriptPath -HardwareName "unit-test-hardware" -RegressionReportPath $reportPath -OutputDir $failedMeasurementOutputDir -FfinderExePath $fixturePath -StartupSamples 2 -QuerySamples 3 -QueryText $queryText
    if ($null -ne $LASTEXITCODE -and $LASTEXITCODE -ne 0) {
        throw "failed measurement measure-v1-baseline.ps1 invocation exited with $LASTEXITCODE"
    }
    $failedMeasurementJsonPath = Join-Path $failedMeasurementOutputDir "v1-baseline.json"
    $failedMeasurementJson = Get-Content -LiteralPath $failedMeasurementJsonPath -Raw | ConvertFrom-Json
    $failedQuery = $failedMeasurementJson.measurements.query
    Assert-True ($failedQuery.status -eq "failed") "A nonzero query process must produce a failed timing record."
    Assert-True ($failedQuery.sample_count -eq 1) "A failed query record must retain the successful sample before the failure."
    Assert-True (@($failedQuery.samples_ms).Count -eq 1) "A failed query record must retain prior raw timing samples."
    Assert-True (($failedQuery.samples_ms[0] -is [ValueType]) -and ($failedQuery.samples_ms[0] -ge 0)) "A failed query record must retain a nonnegative prior raw sample."
    Assert-True ($failedQuery.failed_observation.exit_code -eq 23) "A failed query record must retain the process exit code."
    Assert-True ($failedQuery.failed_observation.stderr.Length -eq 4096) "A failed query record must bound stderr at 4096 characters."

    $markdown = Get-Content -LiteralPath $markdownPath -Raw
    $failedMarkdownPath = Join-Path $failedMeasurementOutputDir "v1-baseline.md"
    $failedMarkdown = Get-Content -LiteralPath $failedMarkdownPath -Raw
    Assert-True ($markdown -match "unit-test-hardware") "Markdown must record hardware name."
    Assert-True ($markdown -match "provided-regression-report") "Markdown must record capture mode."
    Assert-True ($markdown -match [regex]::Escape('`v1-baseline.json`')) "Markdown must preserve the embedded JSON filename as inline code."
    foreach ($sectionName in @("Startup", "Query", "Memory", "Indexing", "Reconciliation")) {
        Assert-True ($markdown -match [regex]::Escape("## $sectionName")) "Markdown must render a separate $sectionName measurement section."
    }
    Assert-True ($failedMarkdown -match [regex]::Escape("failed_observation.exit_code | 23")) "Markdown must render a failed observation exit code explicitly."
    Assert-True ($failedMarkdown -notmatch [regex]::Escape("System.Collections.Specialized.OrderedDictionary")) "Markdown must not stringify failed observations as OrderedDictionary."

    Write-Host "v1 baseline capture test passed"
}
finally {
    $env:FFINDER_FIXTURE_ARGUMENTS_PATH = $null
    $env:FFINDER_FIXTURE_EXPECTED_QUERY = $null
    $env:FFINDER_FIXTURE_STATE_PATH = $null
    $env:FFINDER_FIXTURE_FAIL_ON_SEARCH_AT = $null
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
