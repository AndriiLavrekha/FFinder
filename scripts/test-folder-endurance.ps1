[CmdletBinding()]
param(
    [ValidateRange(1,86400)]
    [int] $Seconds = 75,
    [ValidateRange(0,3600)]
    [int] $IdleSeconds = 0,
    [ValidateRange(0,10000)]
    [int] $StaticFilesPerRoot = 0
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$logDir = Join-Path $root 'artifacts/endurance'
New-Item -ItemType Directory -Path $logDir -Force | Out-Null
$logFile = Join-Path $logDir ("folder-{0}-{1}.txt" -f (Get-Date -Format 'yyyyMMdd-HHmmss'), $PID)
Write-Host "Testing nine temporary roots for at least $Seconds seconds plus $IdleSeconds idle seconds. Log: $logFile"
$prior = @{}
foreach ($key in 'CARGO_TARGET_DIR','RUSTC','RUSTDOC','FFINDER_SOAK_SECONDS','FFINDER_IDLE_SECONDS','FFINDER_STATIC_FILES') {
    $prior[$key] = [Environment]::GetEnvironmentVariable($key)
}
Push-Location $root
try {
    $env:CARGO_TARGET_DIR = Join-Path $root 'target/stable-msvc'
    $env:RUSTC = (& rustup which rustc).Trim()
    $env:RUSTDOC = (& rustup which rustdoc).Trim()
    $env:FFINDER_SOAK_SECONDS = [string] $Seconds
    $env:FFINDER_IDLE_SECONDS = [string] $IdleSeconds
    $env:FFINDER_STATIC_FILES = [string] $StaticFilesPerRoot
    $clock = [Diagnostics.Stopwatch]::StartNew()
    $previous = $null
    & rustup run stable cargo test --release --locked -p ffinder-app --test folder_endurance -- --ignored --nocapture |
        ForEach-Object {
            $_
            if ($_ -match '^(?:cycle|phase)=.* process_id=(\d+)$') {
                # The last sample may arrive after the host has shut down.
                $process = Get-Process -Id ([int] $Matches[1]) -ErrorAction SilentlyContinue
                if ($process) {
                    try {
                        $ms = $clock.ElapsedMilliseconds
                        $cpu = [long]$process.TotalProcessorTime.TotalMilliseconds
                        $sample = "sample_ms=$ms cpu_ms=$cpu working_set_bytes=$($process.WorkingSet64) peak_bytes=$($process.PeakWorkingSet64) private_bytes=$($process.PrivateMemorySize64) handles=$($process.HandleCount) threads=$($process.Threads.Count)"
                        # Percent of one logical processor, averaged over this interval.
                        if ($previous -and $ms - $previous.Ms -ge 500) {
                            $percent = 100.0 * ($cpu - $previous.Cpu) / ($ms - $previous.Ms)
                            $sample += " cpu_pct_one_core=" + $percent.ToString('F2', [Globalization.CultureInfo]::InvariantCulture)
                        }
                        $previous = @{ Ms=$ms; Cpu=$cpu }
                        $sample
                    } finally {
                        $process.Dispose()
                    }
                }
            }
        } | Tee-Object -FilePath $logFile
    if ($LASTEXITCODE -ne 0) { throw "Endurance test failed with exit code $LASTEXITCODE. See $logFile" }
    if (-not (Select-String -LiteralPath $logFile -Pattern '^restart_verified_files=\d+' -Quiet)) {
        throw 'No completed endurance run was reported.'
    }
}
finally {
    Pop-Location
    foreach ($key in $prior.Keys) {
        [Environment]::SetEnvironmentVariable($key, $prior[$key])
    }
}
