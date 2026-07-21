# SCM Smoke Runner Design

## Goal

Provide a Windows PowerShell runner that makes the existing manual SCM smoke
sequence repeatable and records its evidence without treating unexecuted or
failed service lifecycle steps as success.

## Scope

The runner operates on a portable `ffinder-service-host.exe` and its
folder-root config path. It validates the same lifecycle sequence already
listed in the alpha checklist:

1. create the `FFinderService` registration;
2. query its initial state;
3. start it and wait for `RUNNING`;
4. stop it and wait for `STOPPED`;
5. delete the registration.

It does not create an MSI, configure boot start or recovery actions, choose a
service account, alter service authorization, or claim that the run happened
on a clean machine.

## Interface

Create `scripts/invoke-scm-smoke.ps1` with these parameters:

```powershell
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
```

`$ServiceHostPath` and `$FolderRootConfigPath` must resolve to absolute paths.
The service-host executable must already exist. The config directory may be
created only in `-Execute` mode. `$ServiceName` must contain a project-owned
`FFinder` service name and no whitespace or path separators.

The default mode is dry-run. It writes evidence showing every planned command
but does not invoke `sc.exe`, create directories, start a service, or remove a
service. `-Execute` requires Windows and an elevated administrator token.

## Execution Model

The script obtains the repository root from its own path and writes one unique
timestamped evidence directory below `$EvidenceDir`. It writes both:

- `scm-smoke.json` using schema `ffinder-scm-smoke-v1`;
- `SCM-SMOKE.md`, a concise table suitable for attaching to release review.

Each command result records the logical step name, command arguments, start
and end timestamps, exit code, standard output, standard error, and success
state. The evidence also records the platform, elevation result, service name,
input paths, mode, and final outcome.

In `-Execute` mode the runner performs the following commands in order:

```text
sc.exe create <service> binPath= "\"<host>\" --windows-service --folder-root-config \"<config>\""
sc.exe query <service>
sc.exe start <service>
sc.exe query <service>             (polled until RUNNING)
sc.exe stop <service>
sc.exe query <service>             (polled until STOPPED)
sc.exe delete <service>
```

Before creation, the runner queries the service once. Exit code `0` means a
registration already exists and the runner refuses to alter it. The documented
"service does not exist" outcome is the only nonzero query result that permits
creation; any other query failure ends the run as an SCM preflight error. This
preserves an operator-managed service instead of overwriting or deleting it.
If the runner created a registration and a later step fails, it attempts
`sc.exe delete <service>` in `finally` and records that cleanup result
separately. A failed cleanup makes the final outcome failed.

## Error Handling

Preflight failures are written to evidence whenever the evidence directory can
be created. Examples include a relative path, missing executable, missing
administrator token for `-Execute`, unsupported platform, invalid service
name, or an existing service registration.

Command failures do not throw away earlier evidence. The script records the
failure, performs eligible cleanup, writes both evidence files, and exits with
a nonzero code. A successful dry run is explicitly labeled `dry-run`; it is
not a lifecycle pass.

## Tests

Add `scripts/test-scm-smoke.ps1`. It runs only dry-run paths with temporary
fake executable/config inputs and verifies:

- relative and missing service-host inputs fail without invoking SCM;
- dry-run produces JSON and Markdown evidence with the `ffinder-scm-smoke-v1`
  schema, `dry-run` outcome, and all planned lifecycle steps;
- the default mode is dry-run and no service mutation command is invoked;
- invalid service names are rejected;
- evidence directories are unique for separate dry-run invocations.

The test must not require elevation, call `sc.exe`, create a service, or rely
on a pre-existing service registration. Elevated execution remains manual
evidence and is not simulated as a passing lifecycle result.

## Documentation

Update these files:

- `docs/22_admin_guide.md` with dry-run and elevated execution examples;
- `docs/23_troubleshooting.md` with evidence locations and cleanup guidance;
- `docs/24_alpha_release_checklist.md` to use the runner for the SCM section;
- `docs/33_remaining_work.md` to distinguish automated evidence collection
  from the still-required clean-machine manual execution.

## Verification

Run the focused PowerShell test, `rtk cargo fmt --all`, `rtk git diff --check`,
and `rtk powershell -NoProfile -ExecutionPolicy Bypass -File
.\scripts\verify-rust.ps1`. Run the runner only in dry-run mode in this
development environment. A real `-Execute` run remains an elevated manual
check on a clean Windows machine or VM.
