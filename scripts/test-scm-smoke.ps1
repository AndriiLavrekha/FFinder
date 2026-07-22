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

function Assert-Throws {
    param(
        [scriptblock]$Action,
        [string]$Message
    )

    $failed = $false
    try {
        & $Action
    }
    catch {
        $failed = $true
    }

    Assert-True $failed $Message
}

$runnerPath = Join-Path $PSScriptRoot "invoke-scm-smoke.ps1"
Assert-FileExists $runnerPath
$runnerContents = Get-Content -LiteralPath $runnerPath -Raw
Assert-True ($runnerContents -match '\[switch\]\$Execute') "Runner must expose an explicit Execute switch."
Assert-True ($runnerContents -match 'IsInRole\(\[Security\.Principal\.WindowsBuiltInRole\]::Administrator\)') "Execute mode must require elevation."
Assert-True ($runnerContents -match 'sc\.exe') "Runner must record the SCM command boundary."
Assert-True ($runnerContents -match 'SystemDirectory') "SCM commands must use the absolute System32 sc.exe path."
Assert-True ($runnerContents -match 'cleanup') "Runner must record cleanup evidence."
Assert-True ($runnerContents -match 'cleanup-stop') "Failure cleanup must attempt to stop a created service."
Assert-True ($runnerContents -match 'cleanup-wait-stopped') "Failure cleanup must wait for a created service to stop."
Assert-True ($runnerContents -match 'Wait-ForServiceNotFound') "Failure cleanup must verify service removal."
Assert-True ($runnerContents -match 'removalSucceeded') "Failed removal verification must keep cleanup active for retry."
Assert-True ($runnerContents -match 'cleanup_failure_reason') "Cleanup failures must have a specific evidence reason."
Assert-True ($runnerContents -match 'JavaScriptSerializer') "Evidence serialization must avoid the Windows PowerShell ConvertTo-Json hang."
Assert-True ($runnerContents -match 'Read-BoundedCommandOutput') "SCM command output must be bounded before evidence serialization."
Assert-True ($runnerContents -match '& \$FilePath @Arguments') "SCM commands must use native PowerShell argument passing."
Assert-True ($runnerContents -notmatch 'Start-Process -FilePath \$FilePath -ArgumentList \$Arguments') "SCM commands must not use lossy Start-Process argument-array joining."
Assert-True ($runnerContents -match '"\{0\}" service --windows-service --folder-root-config "\{1\}"') "SCM binPath must invoke the unified ffinder.exe binary via its service subcommand."
Assert-True ($runnerContents -match 'function ConvertTo-ProcessArgument') "Runner must define the process-argument escaper for composite arguments."
Assert-True ($runnerContents -match 'function Invoke-RecordedRawCommand') "Runner must define a raw-argument-string invocation for quoting-sensitive commands."
Assert-True ($runnerContents -match 'Invoke-RecordedRawCommand -Name "create"') "The sc.exe create step must use the raw-argument invocation so the quoted binPath survives paths with spaces."

# Functional check of the escaper: extract the function from the runner
# source and exercise it against a space-containing composite binPath.
$escaperMatch = [regex]::Match($runnerContents, '(?s)function ConvertTo-ProcessArgument.*?\r?\n}')
Assert-True $escaperMatch.Success "Escaper function body must be extractable for functional verification."
Invoke-Expression $escaperMatch.Value
$compositeValue = '"C:\Program Files\FFinder\bin\ffinder.exe" service --windows-service --folder-root-config "C:\ProgramData\FFinder\folder-roots.ffroots"'
$escaped = ConvertTo-ProcessArgument -Value $compositeValue
Assert-True ($escaped.StartsWith('"') -and $escaped.EndsWith('"')) "Escaped composite argument must be wrapped in outer quotes."
Assert-True ($escaped.Contains('\"C:\Program Files\FFinder\bin\ffinder.exe\"')) "Inner quotes around the spaced executable path must be backslash-escaped."
$plain = ConvertTo-ProcessArgument -Value 'demand'
Assert-True ($plain -eq 'demand') "Arguments without spaces or quotes must pass through unquoted."

$adminGuide = Get-Content -LiteralPath (Join-Path $PSScriptRoot "..\docs\22_admin_guide.md") -Raw
$troubleshootingGuide = Get-Content -LiteralPath (Join-Path $PSScriptRoot "..\docs\23_troubleshooting.md") -Raw
$releaseChecklist = Get-Content -LiteralPath (Join-Path $PSScriptRoot "..\docs\24_alpha_release_checklist.md") -Raw
Assert-True ($adminGuide -match 'invoke-scm-smoke\.ps1') "Admin guide must document the SCM smoke runner."
Assert-True ($troubleshootingGuide -match 'invoke-scm-smoke\.ps1') "Troubleshooting guide must document the SCM smoke runner."
Assert-True ($releaseChecklist -match 'invoke-scm-smoke\.ps1') "Release checklist must document the SCM smoke runner."
Assert-True ($releaseChecklist -match '-Execute') "Release checklist must distinguish the explicit execute mode."
Assert-True ($releaseChecklist -match 'clean Windows machine or VM') "Release checklist must retain the clean-machine gate."

$tempRoot = Join-Path ([System.IO.Path]::GetTempPath()) ("ffinder-scm-smoke-test-" + [Guid]::NewGuid().ToString("N"))
$hostPath = Join-Path $tempRoot "ffinder.exe"
$configPath = Join-Path $tempRoot "folder-roots.ffroots"
$evidenceRoot = Join-Path $tempRoot "evidence"

try {
    New-Item -ItemType Directory -Path $tempRoot -Force | Out-Null
    Set-Content -LiteralPath $hostPath -Value "fake service host" -NoNewline
    Set-Content -LiteralPath $configPath -Value "ffinder-folder-roots-v1`nend`n" -NoNewline

    & $runnerPath -ServiceHostPath "relative-host.exe" -FolderRootConfigPath $configPath -EvidenceDir (Join-Path $tempRoot "relative-evidence")
    Assert-True ($LASTEXITCODE -ne 0) "Runner must reject a relative service-host path."

    $invalidEvidenceRoot = Join-Path $tempRoot "invalid-evidence"
    & $runnerPath -ServiceHostPath "relative-host.exe" -FolderRootConfigPath $configPath -EvidenceDir $invalidEvidenceRoot
    $invalidRuns = @(Get-ChildItem -LiteralPath $invalidEvidenceRoot -Directory)
    Assert-True ($invalidRuns.Count -eq 1) "Validation failures must create an evidence directory."
    $invalidJson = Get-Content -LiteralPath (Join-Path $invalidRuns[0].FullName "scm-smoke.json") -Raw | ConvertFrom-Json
    Assert-True ($invalidJson.outcome -eq "failed") "Validation failures must record a failed outcome."
    Assert-True ($invalidJson.failure_reason -match "absolute") "Validation evidence must record the failure reason."

    & $runnerPath -ServiceHostPath (Join-Path $tempRoot "missing.exe") -FolderRootConfigPath $configPath -EvidenceDir (Join-Path $tempRoot "missing-evidence")
    Assert-True ($LASTEXITCODE -ne 0) "Runner must reject a missing service-host path."

    & $runnerPath -ServiceHostPath $hostPath -FolderRootConfigPath $configPath -ServiceName "FFinder Service" -EvidenceDir (Join-Path $tempRoot "service-name-evidence")
    Assert-True ($LASTEXITCODE -ne 0) "Runner must reject a service name containing whitespace."

    & $runnerPath -ServiceHostPath $hostPath -FolderRootConfigPath $configPath -EvidenceDir $evidenceRoot

    $runs = @(Get-ChildItem -LiteralPath $evidenceRoot -Directory)
    Assert-True ($runs.Count -eq 1) "Dry-run must create one evidence directory."

    $firstRun = $runs[0].FullName
    $jsonPath = Join-Path $firstRun "scm-smoke.json"
    $markdownPath = Join-Path $firstRun "SCM-SMOKE.md"
    Assert-FileExists $jsonPath
    Assert-FileExists $markdownPath

    $json = Get-Content -LiteralPath $jsonPath -Raw | ConvertFrom-Json
    Assert-True ($json.schema -eq "ffinder-scm-smoke-v1") "Evidence must use the SCM smoke schema."
    Assert-True ($json.mode -eq "dry-run") "Default runner mode must be dry-run."
    Assert-True ($json.outcome -eq "dry-run") "Dry-run must not claim a lifecycle pass."
    Assert-True (($json.steps.name -join ",") -eq "create,query-initial,start,wait-running,stop,wait-stopped,delete") "Dry-run must record every lifecycle step."
    Assert-True (-not ($json.steps | Where-Object { $_.executed })) "Dry-run must not execute service commands."
    Assert-True (-not ($json.steps | Get-Member -Name "exit_code")) "Dry-run steps must not contain command exit codes."
    Assert-True (-not ($json.steps | Where-Object { $_.PSObject.Properties.Name -contains "exit_code" })) "Dry-run evidence must not contain command exit codes."

    $markdown = Get-Content -LiteralPath $markdownPath -Raw
    Assert-True ($markdown -match "dry-run") "Markdown evidence must label dry-run mode."
    Assert-True ($markdown -match "FFinderService") "Markdown evidence must record the service name."

    & $runnerPath -ServiceHostPath $hostPath -FolderRootConfigPath $configPath -EvidenceDir $evidenceRoot

    $runs = @(Get-ChildItem -LiteralPath $evidenceRoot -Directory)
    Assert-True ($runs.Count -eq 2) "Each dry-run must create a unique evidence directory."
    Assert-True (@($runs.FullName | Where-Object { $_ -eq $firstRun }).Count -eq 1) "The first evidence directory must remain intact."

    Write-Host "scm smoke runner test passed"
}
finally {
    if (Test-Path -LiteralPath $tempRoot) {
        Remove-Item -LiteralPath $tempRoot -Recurse -Force
    }
}
