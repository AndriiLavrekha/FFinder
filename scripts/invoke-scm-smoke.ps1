[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)]
    [string]$ServiceHostPath,

    [Parameter(Mandatory = $true)]
    [string]$FolderRootConfigPath,

    [string]$ServiceName = "FFinderService",

    [string]$EvidenceDir = "artifacts/scm-smoke",

    [ValidateRange(1, 120)]
    [int]$TransitionTimeoutSeconds = 30,

    [switch]$Execute
)

$ErrorActionPreference = "Stop"

$MaxCommandOutputCharacters = 8192

function Resolve-AbsolutePath {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path,

        [Parameter(Mandatory = $true)]
        [string]$ParameterName
    )

    if (-not [System.IO.Path]::IsPathRooted($Path)) {
        throw "$ParameterName must be an absolute path."
    }

    [System.IO.Path]::GetFullPath($Path)
}

function Test-IsAdministrator {
    $principal = [Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Get-ScExecutablePath {
    $scPath = Join-Path ([Environment]::SystemDirectory) "sc.exe"
    if (-not (Test-Path -LiteralPath $scPath -PathType Leaf)) {
        throw "SCM executable was not found at the expected System32 path: $scPath"
    }

    [System.IO.Path]::GetFullPath($scPath)
}

function Read-BoundedCommandOutput {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Path,

        [int]$MaximumCharacters = 8192
    )

    $text = [System.IO.File]::ReadAllText($Path)
    if ($null -eq $text) {
        return ""
    }

    if ($text.Length -le $MaximumCharacters) {
        return [string]$text
    }

    return [string]::Concat(
        $text.Substring(0, $MaximumCharacters),
        "`r`n[output truncated at $MaximumCharacters characters]"
    )
}

function Invoke-RecordedCommand {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Name,

        [Parameter(Mandatory = $true)]
        [string]$FilePath,

        [Parameter(Mandatory = $true)]
        [string[]]$Arguments
    )

    $stdoutPath = [System.IO.Path]::GetTempFileName()
    $stderrPath = [System.IO.Path]::GetTempFileName()
    $startedAt = [DateTime]::UtcNow.ToString("o")
    try {
        & $FilePath @Arguments 1> $stdoutPath 2> $stderrPath
        $exitCode = $LASTEXITCODE
        [ordered]@{
            name = $Name
            executed = $true
            arguments = $Arguments
            started_at_utc = $startedAt
            completed_at_utc = [DateTime]::UtcNow.ToString("o")
            exit_code = $exitCode
            stdout = Read-BoundedCommandOutput -Path $stdoutPath -MaximumCharacters $MaxCommandOutputCharacters
            stderr = Read-BoundedCommandOutput -Path $stderrPath -MaximumCharacters $MaxCommandOutputCharacters
            succeeded = ($exitCode -eq 0)
        }
    }
    catch {
        [ordered]@{
            name = $Name
            executed = $true
            arguments = $Arguments
            started_at_utc = $startedAt
            completed_at_utc = [DateTime]::UtcNow.ToString("o")
            exit_code = -1
            stdout = ""
            stderr = $_.Exception.Message
            succeeded = $false
        }
    }
    finally {
        Remove-Item -LiteralPath $stdoutPath, $stderrPath -Force -ErrorAction SilentlyContinue
    }
}

function ConvertTo-ProcessArgument {
    # Escapes one argument for a native process command line under the
    # standard C-runtime parsing rules. PowerShell's native argument passing
    # re-quotes composite arguments that already contain quotes (for example
    # the sc.exe binPath value with a space-containing executable path), so
    # quoting-sensitive commands must compose the raw command line with this
    # escaper instead.
    param(
        [Parameter(Mandatory = $true)]
        [AllowEmptyString()]
        [string]$Value
    )

    if ($Value.Length -gt 0 -and $Value -notmatch '[\s"]') {
        return $Value
    }
    $builder = New-Object System.Text.StringBuilder
    [void]$builder.Append('"')
    $backslashes = 0
    foreach ($character in $Value.ToCharArray()) {
        if ($character -eq '\') {
            $backslashes++
            continue
        }
        if ($character -eq '"') {
            [void]$builder.Append('\' * (2 * $backslashes + 1))
            [void]$builder.Append('"')
        }
        else {
            [void]$builder.Append('\' * $backslashes)
            [void]$builder.Append($character)
        }
        $backslashes = 0
    }
    [void]$builder.Append('\' * (2 * $backslashes))
    [void]$builder.Append('"')
    $builder.ToString()
}

function Invoke-RecordedRawCommand {
    # Like Invoke-RecordedCommand, but the caller supplies the exact raw
    # argument string (already escaped with ConvertTo-ProcessArgument), so
    # PowerShell cannot re-quote composite arguments.
    param(
        [Parameter(Mandatory = $true)]
        [string]$Name,

        [Parameter(Mandatory = $true)]
        [string]$FilePath,

        [Parameter(Mandatory = $true)]
        [string]$RawArguments
    )

    $startedAt = [DateTime]::UtcNow.ToString("o")
    try {
        $startInfo = New-Object System.Diagnostics.ProcessStartInfo
        $startInfo.FileName = $FilePath
        $startInfo.Arguments = $RawArguments
        $startInfo.UseShellExecute = $false
        $startInfo.RedirectStandardOutput = $true
        $startInfo.RedirectStandardError = $true
        $startInfo.CreateNoWindow = $true
        $process = [System.Diagnostics.Process]::Start($startInfo)
        $stdout = $process.StandardOutput.ReadToEnd()
        $stderr = $process.StandardError.ReadToEnd()
        $process.WaitForExit()
        if ($stdout.Length -gt $MaxCommandOutputCharacters) {
            $stdout = $stdout.Substring(0, $MaxCommandOutputCharacters) + "`n[output truncated]"
        }
        if ($stderr.Length -gt $MaxCommandOutputCharacters) {
            $stderr = $stderr.Substring(0, $MaxCommandOutputCharacters) + "`n[output truncated]"
        }
        [ordered]@{
            name = $Name
            executed = $true
            arguments = @($RawArguments)
            started_at_utc = $startedAt
            completed_at_utc = [DateTime]::UtcNow.ToString("o")
            exit_code = $process.ExitCode
            stdout = $stdout
            stderr = $stderr
            succeeded = ($process.ExitCode -eq 0)
        }
    }
    catch {
        [ordered]@{
            name = $Name
            executed = $true
            arguments = @($RawArguments)
            started_at_utc = $startedAt
            completed_at_utc = [DateTime]::UtcNow.ToString("o")
            exit_code = -1
            stdout = ""
            stderr = $_.Exception.Message
            succeeded = $false
        }
    }
}

function Convert-EvidenceToJson {
    param(
        [Parameter(Mandatory = $true)]
        [hashtable]$Evidence
    )

    if ($PSVersionTable.PSEdition -eq "Desktop") {
        Add-Type -AssemblyName System.Web.Extensions -ErrorAction Stop
        $serializer = New-Object System.Web.Script.Serialization.JavaScriptSerializer
        return $serializer.Serialize($Evidence)
    }

    $Evidence | ConvertTo-Json -Depth 12
}

function New-PlannedSteps {
    @(
        [ordered]@{ name = "create"; executed = $false; status = "planned" },
        [ordered]@{ name = "query-initial"; executed = $false; status = "planned" },
        [ordered]@{ name = "start"; executed = $false; status = "planned" },
        [ordered]@{ name = "wait-running"; executed = $false; status = "planned" },
        [ordered]@{ name = "stop"; executed = $false; status = "planned" },
        [ordered]@{ name = "wait-stopped"; executed = $false; status = "planned" },
        [ordered]@{ name = "delete"; executed = $false; status = "planned" }
    )
}

function Wait-ForServiceState {
    param(
        [Parameter(Mandatory = $true)]
        [string]$StepName,

        [Parameter(Mandatory = $true)]
        [string]$ExpectedState,

        [Parameter(Mandatory = $true)]
        [string]$Name,

        [Parameter(Mandatory = $true)]
        [string]$ScExecutablePath,

        [Parameter(Mandatory = $true)]
        [int]$TimeoutSeconds
    )

    $polls = @()
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    do {
        $result = Invoke-RecordedCommand -Name "$StepName-query" -FilePath $ScExecutablePath -Arguments @("query", $Name)
        $polls += $result
        if ($result.succeeded -and $result.stdout -match "STATE\s*:\s*\d+\s+$ExpectedState") {
            return [ordered]@{
                name = $StepName
                executed = $true
                succeeded = $true
                expected_state = $ExpectedState
                polls = $polls
            }
        }

        if ([DateTime]::UtcNow -lt $deadline) {
            Start-Sleep -Seconds 1
        }
    } while ([DateTime]::UtcNow -lt $deadline)

    [ordered]@{
        name = $StepName
        executed = $true
        succeeded = $false
        expected_state = $ExpectedState
        polls = $polls
    }
}

function Wait-ForServiceNotFound {
    param(
        [Parameter(Mandatory = $true)]
        [string]$Name,

        [Parameter(Mandatory = $true)]
        [string]$ScExecutablePath,

        [Parameter(Mandatory = $true)]
        [int]$TimeoutSeconds
    )

    $polls = @()
    $deadline = [DateTime]::UtcNow.AddSeconds($TimeoutSeconds)
    do {
        $result = Invoke-RecordedCommand -Name "cleanup-wait-removed-query" -FilePath $ScExecutablePath -Arguments @("query", $Name)
        $polls += $result
        if ($result.stdout -match "\b1060\b" -or $result.stderr -match "\b1060\b") {
            return [ordered]@{
                name = "cleanup-wait-removed"
                executed = $true
                succeeded = $true
                polls = $polls
            }
        }

        if ([DateTime]::UtcNow -lt $deadline) {
            Start-Sleep -Seconds 1
        }
    } while ([DateTime]::UtcNow -lt $deadline)

    [ordered]@{
        name = "cleanup-wait-removed"
        executed = $true
        succeeded = $false
        polls = $polls
    }
}

function Write-SmokeEvidence {
    param(
        [Parameter(Mandatory = $true)]
        [hashtable]$Evidence,

        [Parameter(Mandatory = $true)]
        [string]$RunDirectory
    )

    $Evidence.completed_at_utc = [DateTime]::UtcNow.ToString("o")
    $jsonPath = Join-Path $RunDirectory "scm-smoke.json"
    $markdownPath = Join-Path $RunDirectory "SCM-SMOKE.md"
    $json = Convert-EvidenceToJson -Evidence $Evidence
    Set-Content -LiteralPath $jsonPath -Value $json -Encoding utf8

    $rows = foreach ($step in $Evidence.steps) {
        $succeeded = if ($step.Contains("succeeded")) { $step.succeeded } else { "planned" }
        "| $($step.name) | $($step.executed) | $succeeded |"
    }

    @"
# FFinder SCM Smoke Evidence

Mode: $($Evidence.mode)
Outcome: $($Evidence.outcome)
Service: $($Evidence.service_name)
Service host: $($Evidence.service_host_path)
Folder-root configuration: $($Evidence.folder_root_config_path)
Transition timeout: $($Evidence.transition_timeout_seconds) seconds

| Step | Executed | Succeeded |
| --- | --- | --- |
$($rows -join [Environment]::NewLine)
"@ | Set-Content -LiteralPath $markdownPath -Encoding utf8
}

$repoRoot = Split-Path -Parent $PSScriptRoot
$evidenceRoot = if ([System.IO.Path]::IsPathRooted($EvidenceDir)) {
    [System.IO.Path]::GetFullPath($EvidenceDir)
}
else {
    Join-Path $repoRoot $EvidenceDir
}
$runName = "run-" + [DateTime]::UtcNow.ToString("yyyyMMddTHHmmssfffZ") + "-" + [Guid]::NewGuid().ToString("N")
$runDirectory = Join-Path $evidenceRoot $runName
New-Item -ItemType Directory -Path $runDirectory -Force | Out-Null

$steps = New-PlannedSteps
$serviceHostPath = $ServiceHostPath
$folderRootConfigPath = $FolderRootConfigPath
$evidence = [ordered]@{
    schema = "ffinder-scm-smoke-v1"
    started_at_utc = [DateTime]::UtcNow.ToString("o")
    completed_at_utc = $null
    mode = if ($Execute) { "execute" } else { "dry-run" }
    outcome = if ($Execute) { "failed" } else { "dry-run" }
    service_name = $ServiceName
    service_host_path = $serviceHostPath
    folder_root_config_path = $folderRootConfigPath
    transition_timeout_seconds = $TransitionTimeoutSeconds
    steps = $steps
    cleanup = [ordered]@{ attempted = $false; succeeded = $false }
}

$createdService = $false
$deleteSucceeded = $false
$removalSucceeded = $false
$failureReason = $null
$scExecutablePath = $null
try {
    $serviceHostPath = Resolve-AbsolutePath -Path $ServiceHostPath -ParameterName "ServiceHostPath"
    $folderRootConfigPath = Resolve-AbsolutePath -Path $FolderRootConfigPath -ParameterName "FolderRootConfigPath"

    if (-not (Test-Path -LiteralPath $serviceHostPath -PathType Leaf)) {
        throw "ServiceHostPath does not exist or is not a file: $serviceHostPath"
    }

    if ($ServiceName -notmatch "^FFinder[A-Za-z0-9_-]*$") {
        throw "ServiceName must be a project-owned FFinder service name without whitespace or path separators."
    }

    $evidence.service_host_path = $serviceHostPath
    $evidence.folder_root_config_path = $folderRootConfigPath

    if ($Execute) {
        if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
            throw "Execute mode is supported only on Windows."
        }

        if (-not (Test-IsAdministrator)) {
            throw "Execute mode requires an elevated Administrator PowerShell session."
        }

        $scExecutablePath = Get-ScExecutablePath
        $configDirectory = Split-Path -Parent $folderRootConfigPath
        if (-not [string]::IsNullOrWhiteSpace($configDirectory)) {
            New-Item -ItemType Directory -Path $configDirectory -Force | Out-Null
        }

        $steps[1] = Invoke-RecordedCommand -Name "query-initial" -FilePath $scExecutablePath -Arguments @("query", $ServiceName)
        if ($steps[1].succeeded) {
            throw "The service '$ServiceName' already exists. The runner will not modify an existing service."
        }
        if ($steps[1].stdout -notmatch "\b1060\b" -and $steps[1].stderr -notmatch "\b1060\b") {
            throw "SCM preflight did not confirm service-not-found (1060)."
        }

        $serviceCommandLine = '"{0}" service --windows-service --folder-root-config "{1}"' -f $serviceHostPath, $folderRootConfigPath
        # The binPath value is a composite quoted command line; compose the
        # raw argument string so PowerShell cannot re-quote it (which breaks
        # when the executable or config path contains a space).
        $rawCreateArguments = (@("create", $ServiceName, "binPath=", $serviceCommandLine, "start=", "demand") |
            ForEach-Object { ConvertTo-ProcessArgument -Value $_ }) -join ' '
        $steps[0] = Invoke-RecordedRawCommand -Name "create" -FilePath $scExecutablePath -RawArguments $rawCreateArguments
        if (-not $steps[0].succeeded) {
            throw "SCM service creation failed."
        }
        $createdService = $true

        $steps[2] = Invoke-RecordedCommand -Name "start" -FilePath $scExecutablePath -Arguments @("start", $ServiceName)
        if (-not $steps[2].succeeded) {
            throw "SCM service start failed."
        }

        $steps[3] = Wait-ForServiceState -StepName "wait-running" -ExpectedState "RUNNING" -Name $ServiceName -ScExecutablePath $scExecutablePath -TimeoutSeconds $TransitionTimeoutSeconds
        if (-not $steps[3].succeeded) {
            throw "The service did not reach RUNNING within $TransitionTimeoutSeconds seconds."
        }

        $steps[4] = Invoke-RecordedCommand -Name "stop" -FilePath $scExecutablePath -Arguments @("stop", $ServiceName)
        if (-not $steps[4].succeeded) {
            throw "SCM service stop failed."
        }

        $steps[5] = Wait-ForServiceState -StepName "wait-stopped" -ExpectedState "STOPPED" -Name $ServiceName -ScExecutablePath $scExecutablePath -TimeoutSeconds $TransitionTimeoutSeconds
        if (-not $steps[5].succeeded) {
            throw "The service did not reach STOPPED within $TransitionTimeoutSeconds seconds."
        }

        $steps[6] = Invoke-RecordedCommand -Name "delete" -FilePath $scExecutablePath -Arguments @("delete", $ServiceName)
        $deleteSucceeded = $steps[6].succeeded
        if (-not $deleteSucceeded) {
            throw "SCM service deletion failed."
        }

        $removal = Wait-ForServiceNotFound -Name $ServiceName -ScExecutablePath $scExecutablePath -TimeoutSeconds $TransitionTimeoutSeconds
        $steps += $removal
        $removalSucceeded = $removal.succeeded
        if (-not $removal.succeeded) {
            throw "SCM service removal was not observable within $TransitionTimeoutSeconds seconds."
        }

        $evidence.outcome = "passed"
    }
}
catch {
    $failureReason = $_.Exception.Message
    $evidence.outcome = "failed"
    $evidence.failure_reason = $failureReason
}
finally {
    if ($createdService -and (-not $deleteSucceeded -or -not $removalSucceeded)) {
        $evidence.cleanup.attempted = $true
        $cleanupSteps = @()
        $cleanupFailures = @()
        $cleanupStop = Invoke-RecordedCommand -Name "cleanup-stop" -FilePath $scExecutablePath -Arguments @("stop", $ServiceName)
        $cleanupSteps += $cleanupStop
        $cleanupStopAccepted = $cleanupStop.succeeded -or (($cleanupStop.stdout + $cleanupStop.stderr) -match "\b1060\b|\b1062\b")
        if (-not $cleanupStopAccepted) {
            $cleanupFailures += "cleanup-stop"
        }
        $cleanupWaitStopped = Wait-ForServiceState -StepName "cleanup-wait-stopped" -ExpectedState "STOPPED" -Name $ServiceName -ScExecutablePath $scExecutablePath -TimeoutSeconds $TransitionTimeoutSeconds
        $cleanupSteps += $cleanupWaitStopped
        if (-not $cleanupWaitStopped.succeeded) {
            $cleanupFailures += "cleanup-wait-stopped"
        }
        $cleanupDelete = Invoke-RecordedCommand -Name "cleanup-delete" -FilePath $scExecutablePath -Arguments @("delete", $ServiceName)
        $cleanupSteps += $cleanupDelete
        $cleanupDeleteAccepted = $cleanupDelete.succeeded -or (($cleanupDelete.stdout + $cleanupDelete.stderr) -match "\b1060\b")
        if (-not $cleanupDeleteAccepted) {
            $cleanupFailures += "cleanup-delete"
        }
        $cleanupWaitRemoved = Wait-ForServiceNotFound -Name $ServiceName -ScExecutablePath $scExecutablePath -TimeoutSeconds $TransitionTimeoutSeconds
        $cleanupSteps += $cleanupWaitRemoved
        if (-not $cleanupWaitRemoved.succeeded) {
            $cleanupFailures += "cleanup-wait-removed"
        }
        $evidence.cleanup.steps = $cleanupSteps
        $evidence.cleanup.succeeded = $cleanupFailures.Count -eq 0
        if (-not $evidence.cleanup.succeeded) {
            $evidence.cleanup_failure_reason = "Cleanup failed at: $($cleanupFailures -join ', ')."
            $evidence.failure_reason = "$failureReason $($evidence.cleanup_failure_reason)"
        }
    }

    Write-SmokeEvidence -Evidence $evidence -RunDirectory $runDirectory
}

Write-Output $runDirectory
if ($evidence.outcome -eq "failed") {
    exit 1
}
