# SCM Smoke Runner Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a fail-closed PowerShell runner that records dry-run and elevated SCM smoke evidence for `ffinder-service-host.exe` without treating unexecuted lifecycle steps as successful validation.

**Architecture:** `scripts/invoke-scm-smoke.ps1` owns validation, dry-run planning, evidence serialization, and the explicit elevated execution path. `scripts/test-scm-smoke.ps1` uses only temporary fake paths and dry-run mode. Existing release, admin, troubleshooting, and alpha-checklist documentation point operators to the runner while preserving the clean-machine/elevated evidence gate.

**Tech Stack:** Windows PowerShell, `sc.exe`, project-owned JSON/Markdown evidence files, existing PowerShell script-test pattern, Rust workspace verification.

## Global Constraints

- The default runner mode is dry-run; only `-Execute` may invoke `sc.exe` or create the config directory.
- Never install, alter, start, stop, or delete a pre-existing service registration.
- Do not add MSI creation, service-account configuration, boot start, recovery actions, or service authorization changes.
- Dry-run tests must not require elevation or call `sc.exe`.
- Use `rtk` commands in this repository and `scripts/verify-rust.ps1` for full Rust verification.
- Keep manual elevated SCM execution recorded as evidence, not as an automated success claim.
- Update `docs/33_remaining_work.md`, `project-progress/`, and Obsidian notes at the milestone.

---

### Task 1: Add Dry-Run Evidence Runner

**Files:**
- Create: `scripts/invoke-scm-smoke.ps1`
- Create: `scripts/test-scm-smoke.ps1`

**Interfaces:**
- Produces: `invoke-scm-smoke.ps1 -ServiceHostPath <absolute exe> -FolderRootConfigPath <absolute config> [-ServiceName FFinderService] [-EvidenceDir artifacts/scm-smoke] [-TransitionTimeoutSeconds 30] [-Execute]`
- Produces: `<unique evidence dir>/scm-smoke.json` with `schema = "ffinder-scm-smoke-v1"`
- Produces: `<unique evidence dir>/SCM-SMOKE.md`

- [ ] **Step 1: Write failing dry-run tests**

Create `scripts/test-scm-smoke.ps1` using the existing `Assert-True` and
`Assert-FileExists` helpers from `scripts/test-release-packaging.ps1`. The
test creates a temporary fake `ffinder-service-host.exe` and absolute config
path, then invokes the runner without `-Execute` twice:

```powershell
& $runnerPath -ServiceHostPath $hostPath -FolderRootConfigPath $configPath -EvidenceDir $evidenceRoot

$evidenceRuns = Get-ChildItem -LiteralPath $evidenceRoot -Directory
Assert-True ($evidenceRuns.Count -eq 1) "Dry-run must create one evidence directory."

$json = Get-Content -LiteralPath (Join-Path $evidenceRuns[0].FullName "scm-smoke.json") -Raw | ConvertFrom-Json
Assert-True ($json.schema -eq "ffinder-scm-smoke-v1") "Evidence must use the SCM smoke schema."
Assert-True ($json.mode -eq "dry-run") "Default runner mode must be dry-run."
Assert-True ($json.outcome -eq "dry-run") "Dry-run must not claim a lifecycle pass."
Assert-True (($json.steps.name -join ",") -eq "create,query-initial,start,wait-running,stop,wait-stopped,delete") "Dry-run must record every lifecycle step."
Assert-True (-not ($json.steps | Where-Object { $_.executed })) "Dry-run must not execute service commands."
```

Add assertions that a relative host path, a missing host path, and
`-ServiceName "FFinder Service"` each terminate with an error. Invoke the
runner a second time and assert the evidence directory path differs from the
first run.

- [ ] **Step 2: Run the test to verify RED**

Run:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-scm-smoke.ps1
```

Expected: failure because `scripts/invoke-scm-smoke.ps1` does not exist.

- [ ] **Step 3: Implement the dry-run path**

Create `scripts/invoke-scm-smoke.ps1` with the public parameter block from
the design. Add these helpers:

```powershell
function Resolve-RepoPath {
    param([string]$Path)

    $repoRoot = Split-Path -Parent $PSScriptRoot
    if ([System.IO.Path]::IsPathRooted($Path)) {
        return $Path
    }
    Join-Path $repoRoot $Path
}

function New-ScmSmokeEvidenceDirectory {
    param([string]$EvidenceRoot)

    $runName = "run-" + [DateTime]::UtcNow.ToString("yyyyMMddTHHmmssfffZ") + "-" + [Guid]::NewGuid().ToString("N")
    $runDirectory = Join-Path $EvidenceRoot $runName
    New-Item -ItemType Directory -Path $runDirectory -Force | Out-Null
    $runDirectory
}

function Test-ServiceName {
    param([string]$ServiceName)

    $ServiceName -match '^FFinder[A-Za-z0-9_-]*$'
}
```

Require absolute host/config paths, require the host file to exist, validate
the service name with `Test-ServiceName`, and create the evidence directory.
Build exactly these planned step objects with `executed = $false`:

```powershell
$steps = @(
    [ordered]@{ name = "create"; executed = $false },
    [ordered]@{ name = "query-initial"; executed = $false },
    [ordered]@{ name = "start"; executed = $false },
    [ordered]@{ name = "wait-running"; executed = $false },
    [ordered]@{ name = "stop"; executed = $false },
    [ordered]@{ name = "wait-stopped"; executed = $false },
    [ordered]@{ name = "delete"; executed = $false }
)
```

In dry-run mode, write the ordered evidence object below and exit `0` without
calling `sc.exe`:

```powershell
$evidence = [ordered]@{
    schema = "ffinder-scm-smoke-v1"
    started_at_utc = [DateTime]::UtcNow.ToString("o")
    completed_at_utc = [DateTime]::UtcNow.ToString("o")
    mode = "dry-run"
    outcome = "dry-run"
    service_name = $ServiceName
    service_host_path = $ServiceHostPath
    folder_root_config_path = $FolderRootConfigPath
    transition_timeout_seconds = $TransitionTimeoutSeconds
    steps = $steps
    cleanup = [ordered]@{ attempted = $false; succeeded = $false }
}
```

Serialize it with `ConvertTo-Json -Depth 8` into `scm-smoke.json`, then write
`SCM-SMOKE.md` with mode, outcome, paths, and a table generated from `$steps`.

- [ ] **Step 4: Run the test to verify GREEN**

Run the command from Step 2.

Expected: `scm smoke runner test passed` with no service mutation.

- [ ] **Step 5: Commit the dry-run runner**

```powershell
rtk git add scripts/invoke-scm-smoke.ps1 scripts/test-scm-smoke.ps1
rtk git commit -m "Add SCM smoke dry-run runner"
```

### Task 2: Add Explicit Elevated Execution And Cleanup Recording

**Files:**
- Modify: `scripts/invoke-scm-smoke.ps1`
- Modify: `scripts/test-scm-smoke.ps1`

**Interfaces:**
- Consumes: dry-run evidence model from Task 1
- Produces: `-Execute` command results with `exit_code`, `stdout`, `stderr`, `executed`, and `succeeded`
- Produces: cleanup evidence only when this runner created the service

- [ ] **Step 1: Write failing execution-gate tests**

Extend `scripts/test-scm-smoke.ps1` with static contract assertions and a
non-mutating parameter check:

```powershell
$runnerContents = Get-Content -LiteralPath $runnerPath -Raw
Assert-True ($runnerContents -match '\[switch\]\$Execute') "Runner must expose an explicit Execute switch."
Assert-True ($runnerContents -match 'IsInRole\(\[Security\.Principal\.WindowsBuiltInRole\]::Administrator\)') "Execute mode must require elevation."
Assert-True ($runnerContents -match 'sc\.exe') "Runner must record the SCM command boundary."
Assert-True ($runnerContents -match 'cleanup') "Runner must record cleanup evidence."
```

Add a dry-run assertion that the generated evidence does not contain an
`exit_code` for planned commands, proving dry-run and execution result shapes
are distinct.

- [ ] **Step 2: Run the test to verify RED**

Run:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-scm-smoke.ps1
```

Expected: failure because the runner has no elevated execution boundary.

- [ ] **Step 3: Implement the execution boundary**

Add an elevation helper and a process-recording helper:

```powershell
function Test-IsAdministrator {
    $principal = [Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()
    $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
}

function Invoke-RecordedCommand {
    param(
        [string]$Name,
        [string]$FilePath,
        [string[]]$Arguments
    )

    $stdoutPath = [IO.Path]::GetTempFileName()
    $stderrPath = [IO.Path]::GetTempFileName()
    $startedAt = [DateTime]::UtcNow.ToString("o")
    try {
        $process = Start-Process -FilePath $FilePath -ArgumentList $Arguments -NoNewWindow -Wait -PassThru -RedirectStandardOutput $stdoutPath -RedirectStandardError $stderrPath
        [ordered]@{
            name = $Name
            executed = $true
            arguments = $Arguments
            started_at_utc = $startedAt
            completed_at_utc = [DateTime]::UtcNow.ToString("o")
            exit_code = $process.ExitCode
            stdout = Get-Content -LiteralPath $stdoutPath -Raw
            stderr = Get-Content -LiteralPath $stderrPath -Raw
            succeeded = ($process.ExitCode -eq 0)
        }
    }
    finally {
        Remove-Item -LiteralPath $stdoutPath, $stderrPath -Force -ErrorAction SilentlyContinue
    }
}
```

When `-Execute` is absent, preserve Task 1 behavior. When it is present,
reject non-Windows or non-elevated execution before any `sc.exe` invocation.
Create the config directory only after those checks pass.

Query the service before creation. An exit code of `0` fails with an
`existing_service` preflight result. Permit creation only when the query output
contains `1060`; any other nonzero query result fails with an
`scm_query_preflight_failed` result.

Use `Invoke-RecordedCommand` for `create`, `query-initial`, `start`, `stop`,
and `delete`. Construct the create `binPath=` argument from the absolute
service host and config paths with `--windows-service` and
`--folder-root-config`. Poll `sc.exe query` once per second up to
`$TransitionTimeoutSeconds` and append each poll result under
`wait-running`/`wait-stopped`; success requires `RUNNING`/`STOPPED` in the
query output.

Track `$createdService = $true` only after a successful create. In `finally`,
when `$createdService` is true and delete has not succeeded, invoke a cleanup
delete and store its full result in `$evidence.cleanup`. A nonzero lifecycle
or cleanup result sets `outcome = "failed"` and exits nonzero after evidence
files are written. A successful executed lifecycle sets `outcome = "passed"`.

- [ ] **Step 4: Run the test to verify GREEN**

Run the command from Step 2.

Expected: `scm smoke runner test passed`; the test still invokes only dry-run
mode and does not require elevation.

- [ ] **Step 5: Commit the execution boundary**

```powershell
rtk git add scripts/invoke-scm-smoke.ps1 scripts/test-scm-smoke.ps1
rtk git commit -m "Add SCM smoke execution evidence"
```

### Task 3: Wire Operator Documentation And Verify

**Files:**
- Modify: `docs/22_admin_guide.md`
- Modify: `docs/23_troubleshooting.md`
- Modify: `docs/24_alpha_release_checklist.md`
- Modify: `docs/33_remaining_work.md`
- Modify: `project-progress/Progress.md`
- Modify: `project-progress/Tasks.md`

**Interfaces:**
- Consumes: `scripts/invoke-scm-smoke.ps1`
- Produces: operator instructions that distinguish dry-run evidence from elevated clean-machine execution evidence

- [ ] **Step 1: Add failing documentation assertions**

Extend `scripts/test-scm-smoke.ps1` to read the three operator documents and
assert each contains `invoke-scm-smoke.ps1`. Assert the checklist contains
both `-Execute` and `clean Windows machine or VM`.

- [ ] **Step 2: Run the test to verify RED**

Run:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-scm-smoke.ps1
```

Expected: failure because the documentation does not yet reference the runner.

- [ ] **Step 3: Update the operator documents**

Add these exact examples to the admin guide and checklist:

```powershell
# Non-mutating preflight and evidence capture.
.\scripts\invoke-scm-smoke.ps1 `
  -ServiceHostPath 'C:\Program Files\FFinder\bin\ffinder-service-host.exe' `
  -FolderRootConfigPath 'C:\ProgramData\FFinder\folder-roots.ffroots'

# Elevated clean-machine lifecycle execution.
.\scripts\invoke-scm-smoke.ps1 `
  -ServiceHostPath 'C:\Program Files\FFinder\bin\ffinder-service-host.exe' `
  -FolderRootConfigPath 'C:\ProgramData\FFinder\folder-roots.ffroots' `
  -Execute
```

Document that evidence is written under `artifacts/scm-smoke`, dry-run is not
a passing lifecycle result, and an existing `FFinderService` blocks execution
without modification. Update troubleshooting with failed-cleanup guidance and
retain `sc.exe delete FFinderService` as an elevated manual recovery command.
Update `docs/33_remaining_work.md` to say the runner automates evidence
collection but the clean-machine elevated execution is still required.

- [ ] **Step 4: Run the focused test to verify GREEN**

Run the command from Step 2.

Expected: `scm smoke runner test passed`.

- [ ] **Step 5: Run the final verification set**

Run:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\test-scm-smoke.ps1
rtk cargo fmt --all
rtk git diff --check
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
```

Expected: all commands exit `0`; no elevated SCM command is run.

- [ ] **Step 6: Record progress and commit**

Update project progress and Obsidian with RED/GREEN evidence, the runner
scope, and the still-open clean-machine elevated validation. Then commit:

```powershell
rtk git add scripts docs project-progress
rtk git commit -m "Document SCM smoke evidence runner"
```
