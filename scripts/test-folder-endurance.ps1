[CmdletBinding()]
param(
    [ValidateRange(1,86400)]
    [int] $Seconds = 75
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$logDir = Join-Path $root 'artifacts/endurance'
New-Item -ItemType Directory -Path $logDir -Force | Out-Null
$logFile = Join-Path $logDir ("folder-{0}-{1}.txt" -f (Get-Date -Format 'yyyyMMdd-HHmmss'), $PID)
Write-Host "Testing nine temporary roots for at least $Seconds seconds. Log: $logFile"
$prior = @{}
foreach ($key in 'CARGO_TARGET_DIR','RUSTC','RUSTDOC','FFINDER_SOAK_SECONDS') {
    $prior[$key] = [Environment]::GetEnvironmentVariable($key)
}
Push-Location $root
try {
    $env:CARGO_TARGET_DIR = Join-Path $root 'target/stable-msvc'
    $env:RUSTC = (& rustup which rustc).Trim()
    $env:RUSTDOC = (& rustup which rustdoc).Trim()
    $env:FFINDER_SOAK_SECONDS = [string] $Seconds
    $sampleTime = [DateTime]::MinValue
    & rustup run stable cargo test --release --locked -p ffinder-service-host --test folder_endurance -- --ignored --nocapture |
        ForEach-Object {
            $_
            if ($_ -match '^cycle=.* process_id=(\d+)$' -and [DateTime]::UtcNow -ge $sampleTime) {
                $process = Get-Process -Id ([int] $Matches[1]) -ErrorAction SilentlyContinue
                if ($process) {
                    "working_set_bytes=$($process.WorkingSet64) peak_bytes=$($process.PeakWorkingSet64)"
                }
                $sampleTime = [DateTime]::UtcNow.AddMinutes(1)
            }
        } | Tee-Object -FilePath $logFile
    if ($LASTEXITCODE -ne 0) { throw "Endurance test failed with exit code $LASTEXITCODE. See $logFile" }
    if (-not (Select-String -LiteralPath $logFile -Pattern '^cycles=\d+ ' -Quiet)) {
        throw 'No completed endurance run was reported.'
    }
}
finally {
    Pop-Location
    foreach ($key in $prior.Keys) {
        [Environment]::SetEnvironmentVariable($key, $prior[$key])
    }
}
