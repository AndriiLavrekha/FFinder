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

- Start `ffinder tray` under your own Windows account. Use the same account for the CLI and GUI.
- The HUD shows a "Service unavailable" banner and retries automatically with backoff; it reconnects on its own once the service is back.
- Use `ffinder status --output human` to check whether the CLI can connect.
- Use `ffinder diagnostics collect --output json` when the service is reachable but the failing subsystem is unclear.
- Use `ffinder diagnostics repair-plan --output json` to convert dirty/stale state into recommended operator actions. This command is read-only and does not execute repairs.
- Use `ffinder diagnostics bundle <output-dir> --output json` when you need a support artifact containing the manifest and service-state snapshot.
- Add `--include-log <log-file>` only for explicit local logs you choose to share. Included logs are copied under `logs/` and each log file is capped at 1 MiB.
- If startup reports missing LOCALAPPDATA, check the Windows user profile. The service refuses to fall back to a shared directory.

## Tray Icon Or Shutdown Problems

- Look for the blue folder and magnifier under **Show hidden icons**. Run `ffinder.exe` again to show the existing search window. The explicit `gui` command has no tray.
- Closing the search window is not an exit: the window hides and the tray plus service keep running. Use the tray's "Exit tray" to end the tray (the service keeps running by design).
- Right-click the tray icon and choose **Diagnostics** to refresh service status and review folder coverage. If a folder is offline, reconnect it before rebuilding.
- If a new build cannot negotiate with an older service, exit the previous tray, run the previous executable's `admin shutdown`, then relaunch the new executable. Use the same Windows account.

If Windows temporarily removes the tray icon, FFinder retries registration three times after the taskbar returns. If recovery fails, the search window offers **Exit tray**. Exit and reopen the app. A service command reporting that another host owns the endpoint usually means an instance is already available. Check `ffinder status` under the same account.

A control request waits up to three seconds for a response after connecting. Search responses have a 60-second transport deadline. Rebuild, reconciliation and removal allow five minutes. After a timeout, refresh status before repeating a change because server work may still complete.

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
- Use `ffinder diagnostics bundle <output-dir>` to save that state for later review. Add `--include-log <log-file>` only when a specific log file is needed.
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

## Cache cleanup failed

A program holding a snapshot open can delay deletion. Close the program holding the file, free space if needed, and retry the same cache action in Settings. Restart FFinder to resume recorded cleanup. Check the cache setting again. Clear cache allows a later scan to rebuild snapshots. Choose Disable and clear to keep them off.

Leave the recovery markers in place. Indexed names and paths can remain on disk until deletion succeeds. If the original operation could not record its intent, retry it even after restarting.

## Returning to Preview 10 or 11

Preview 12 upgrades enabled cache policies so earlier builds cannot restore snapshots during interrupted cleanup. For a planned downgrade, use **Disable and clear** in Preview 12 first. Confirm it succeeds, exit FFinder completely, then start the older version. Caching stays off until explicitly enabled.

If you already downgraded and see a cache recovery warning, search can still rebuild from folders. Cache controls and folder removal may be unavailable. Exit the older build and complete Disable and clear in Preview 12. Keep the policy file and recovery markers intact.

## Unsigned Artifact Warning

Windows may warn when running unsigned preview binaries. Verify `SHA256SUMS.txt` and use only artifacts from the project release page or local builds you created yourself.
