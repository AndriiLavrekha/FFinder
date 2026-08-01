# FFinder Troubleshooting Guide

Status: pre-alpha troubleshooting guide

## Service Unavailable

Symptom:

```text
status=error
code=service_unavailable
```

Meaning: the CLI or GUI could not reach the FFinder IPC endpoint.

Actions:

- Confirm a compatible FFinder service is running: `ffinder tray` supervises a portable service automatically, `ffinder service` runs one in the foreground, and `sc.exe query FFinderService` checks an installed service.
- The HUD shows a "Service unavailable" banner and retries automatically with backoff; it reconnects on its own once the service is back.
- Use `ffinder status --output human` to check whether the CLI can connect.
- Use `ffinder diagnostics collect --output json` when the service is reachable but the failing subsystem is unclear. Its `health_timeline` field shows the privacy-safe bounded event history and authoritative successful-reconcile timestamps.
- Use `ffinder diagnostics repair-plan --output json` to convert dirty/stale state into recommended operator actions. This command is read-only and does not execute repairs.
- Use `ffinder diagnostics bundle <output-dir> --output json` when you need a support artifact containing the manifest, service-state snapshot, and explicit bounded health timeline.
- `health-timeline.json` retains the most recent 256 fixed-shape events and exports only timestamps, fixed kinds/reasons, safe numeric root identifiers, and successful-reconcile timestamps. It contains no paths, queries/results, profiles, SIDs, raw errors, command lines, or logs.
- Add `--include-log <log-file>` only for explicit local logs you choose to share. Included logs are copied under `logs/` and each log file is capped at 1 MiB.
- A failed timeline event does not repair anything automatically. Use `diagnostics repair-plan` for recommendations, then choose any rebuild or rescan command explicitly.
- Do not expect the portable ZIP to install a production service by itself; use `ffinder admin service install --auto-start` (elevated) for an installed service.

## Tray Icon Or Shutdown Problems

- Tray icon missing: confirm `ffinder tray` is running (`Get-Process ffinder`), check the taskbar overflow area, and start a second `ffinder tray` — it asks the existing tray to show the search window and exits.
- Closing the search window is not an exit: the window hides and the tray plus service keep running. Use the tray's "Exit tray" to end the tray (the service keeps running by design).
- "Shut down server" or `ffinder admin shutdown` reports permission denied (exit 6): against an installed service the request requires an elevated (UAC-consented) administrator token; the tray routes through the UAC prompt, and a plain non-elevated prompt is denied by design. Against a portable service it must come from the same user that started the service.
- Service does not start at boot: confirm the install used `--auto-start` (`sc.exe qc FFinderService` shows `AUTO_START`); tray does not start at login: run `ffinder admin startup status`.

## Windows Service Lifecycle Smoke

Symptom: elevated SCM smoke fails during install/start/stop/uninstall validation.

Actions:

- Confirm PowerShell is elevated.
- Run `.\scripts\invoke-scm-smoke.ps1` without `-Execute` first to capture a non-mutating preflight evidence record under `artifacts/scm-smoke`.
- Run `.\scripts\invoke-scm-smoke.ps1 -ServiceHostPath <absolute exe> -FolderRootConfigPath <absolute config> -Execute` only on a clean Windows machine or VM. It refuses an existing `FFinderService` without changing it.
- Confirm the unified `ffinder.exe` exists at the path passed to the runner when running the current ignored SCM adapter smoke test.
- Confirm `C:\ProgramData\FFinder` exists and is writable by the chosen service context.
- Use `sc.exe qc FFinderService` to confirm the service command line includes `--windows-service` and the expected `--folder-root-config` path.
- Use `sc.exe query FFinderService` to inspect whether a previous smoke left a service registration behind.
- Use `sc.exe delete FFinderService` from an elevated shell to remove a failed test registration before retrying.
- If an evidence file reports `cleanup.succeeded=false`, preserve the evidence directory, inspect the recorded `cleanup` command output, then use the elevated `sc.exe delete FFinderService` recovery command only after confirming the service belongs to the smoke run.
- If start/stop fails, inspect the service status code from `sc.exe query FFinderService`, check the Windows Event Viewer system/service logs, and verify the configured folder-root path can be read by the service context.
- Current automated verification does not run elevated SCM start/stop checks; record those results manually before release claims.

## Rebuild Required

Symptom: status or GUI diagnostics report a stale or rebuild-required volume.

Meaning: the service detected a journal mismatch, truncated range, corrupt snapshot, or another condition that requires a rebuild before freshness can be trusted.

Actions:

- Inspect `ffinder status --output json`.
- Run `ffinder diagnostics repair-plan --output human` to see the recommended explicit operator action.
- Run `ffinder rebuild <target> --force` only when intentionally requesting rebuild work.
- Treat rebuild as an explicit operator action; the service still makes the authorization decision.

## Folder Root Offline Or Stale

Symptom: `ffinder folders` reports `freshness=offline` or `freshness=stale`.

Meaning:

- `offline` means the configured folder root is not currently available.
- `stale` means the service has state for the root but freshness is not current.

Actions:

- Confirm the path is reachable.
- Reconnect removable or network storage.
- For removable drives, verify the drive letter or mount path is the same path that was configured as the folder root.
- For network shares, confirm the same Windows user context that runs the service can access the share; mapped drive letters may not exist for a service account.
- Run `ffinder folders rebuild <id> --force --output human` after reconnecting a root when you want an explicit rescan.
- Use `ffinder diagnostics collect --output json` to view volume freshness and folder-root state together.
- Use `ffinder diagnostics bundle <output-dir>` to save that state and the privacy-safe bounded health timeline for later review. Add `--include-log <log-file>` only when a specific log file is needed.
- Treat `stale` as an honest limitation for folder fallback roots. Watcher events and reconciliation can recover indexed rows, but pre-alpha builds do not claim journal-like freshness for network or removable locations.

## Invalid Query

Symptom: `ffinder search` exits with code `4`.

Actions:

- Check field spelling and quoting.
- Start with a simple literal query and add filters one at a time.
- Use `--output json` for stable machine-readable diagnostics.

## Permission Denied

Symptom: CLI exits with code `6`.

Meaning: the service rejected the request as unauthorized or not explicitly confirmed.

Actions:

- Confirm the current user is allowed to perform the requested operation.
- Remember search and administrative actions are separate authorization surfaces.

## Unsigned Artifact Warning

Windows may warn when running unsigned preview binaries. Verify `SHA256SUMS.txt` and use only artifacts from the project release page or local builds you created yourself.
