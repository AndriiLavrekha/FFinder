# GUI MVP Reference

Status: Phase 07 implemented MVP client, hosted by the unified shell

The GUI is a local Windows desktop client for the FFinder service inside the unified `ffinder.exe`. It is an unprivileged IPC client: status, search, paging, cancellation, and service errors go through the same project-owned named-pipe protocol used by the CLI.

## Run

```powershell
ffinder tray   # tray icon + search window; closing the window hides it
ffinder gui    # plain window without a tray (compatibility/diagnostics)
```

The GUI expects the local service named pipe `ffinder-service`. If the service is not running, a banner reports the disconnected state and the client retries automatically with doubling backoff (1 s to 30 s); service-backed actions are disabled until it reconnects. Under `ffinder tray` in portable mode, the tray starts and supervises the service itself. The GUI does not perform privileged indexing work.

See `docs/35_unified_app_shell.md` for tray menu behavior, hide-on-close, single instance, and shutdown authorization.

## Search

The first screen is the search workspace. Enter an MVP query such as:

```text
src ext:rs
```

The result table shows:

- name, derived from the returned path;
- path, returned by IPC search rows;
- size, modified, and kind columns, currently shown as `unknown` until richer result metadata is added to the service contract;
- source, which identifies volume or folder-root origin when the service provides it;
- actions to open the file, open its containing folder, or copy the path.

The table uses paged IPC responses and a virtualized `egui_extras` table. Name and path columns can be sorted locally without refetching.

## Status And Freshness

The Settings and Diagnostics views show indexed volumes, folder roots, service health, current generation, client SID, dirty/replaying volumes, stale/offline folder roots, rebuild-required state, and service-unavailable state.

`rebuild_required`, `dirty`, and `replaying` freshness are visible warnings. The GUI does not bypass service authorization or expose privileged mutation controls in this phase.

## Connection State And Root Advisories

Service condition is reported in two independent layers, because a single degraded folder root does not mean the service is degraded.

The **connection state** covers the client's relationship with the service. Each non-nominal state shows a banner and one safe next action:

| State | Meaning | Actions enabled |
| --- | --- | --- |
| `Connecting` | No status reply yet this session | No |
| `Starting` | Service answers; index still coming up | Yes |
| `Connected` | Nominal; no banner shown | Yes |
| `Rebuilding` | Service reports a rebuild is required | Yes |
| `ShuttingDown` | A shutdown was accepted | No |
| `Disconnected` | Transport failure; auto-retry is running | No |
| `PermissionDenied` | Service refused this client | No |

`Starting` and `Rebuilding` keep actions enabled because the service does answer requests; results may be incomplete and the banner says so. `Disconnected` and `PermissionDenied` both auto-retry on a doubling backoff capped at 30 seconds — permission can be regained, so denial is retried, but never at the initial one-second rate.

**Root advisories** are separate and per-root, derived from each root's reported freshness. A `stale` root advises a rebuild; an `offline` root advises reconnecting the drive or share, or removing the root. A connection with one offline root stays `Connected`, and only that root is flagged. Both layers are derived from the existing status, folder-root, and IPC error values; there is no second status protocol.

## Keyboard-First Result Actions

Results can be driven entirely from the keyboard:

| Key | Action |
| --- | --- |
| `Down` / `Up` | Move the highlight; clamps at the ends rather than wrapping |
| `Enter` | Open the highlighted result |
| `Ctrl+Enter` | Open the containing folder |
| `Ctrl+C` | Copy the highlighted path |

Selection starts empty, so the first `Down` lands on the first row. `Enter` while the search box has focus still runs the search — the activating keys apply only once focus has left the box. The `Open`, `Folder`, and `Copy` row buttons select the row and then run the identical action, so mouse and keyboard share one path.

Sorting moves rows, so the highlight follows the selected *file* rather than its old row index. Loading another page keeps the current highlight; running a new search clears it.

Actions run through the existing Explorer and clipboard boundaries. A failure — an access denial, a deleted file — is reported as actionable feedback beneath the table instead of failing silently.

Reopening the HUD after hiding it restores focus to the search box and retains the previous results and highlight, so a hidden HUD resumes where it left off. Closing the window continues to hide rather than exit.

## Local Profile

The Settings view includes a local profile surface. On startup, it resolves `%LOCALAPPDATA%\FFinder\profile.ffprofile` when no profile path has been selected and loads it when present; users can still enter another profile file path, load saved filters/bookmarks, save the current search text as a named filter, and save a named bookmark path. It also retains the selected panel, accepted metadata warning, window placement/size, local sort choice, and result-column visibility/width.

Profile files use the project-owned versioned `FFINDER-USER-PROFILE` text format. These controls operate on local files only. They do not contact IPC, do not query the service directly, and do not bypass service authorization. Saves occur after user preference changes through an atomic local-file replacement; search results, IPC responses, service status, and credentials are not profile data.

## Metadata Warning

On startup the GUI shows the accepted MVP system-wide metadata warning:

```text
FFinder MVP uses local system-wide metadata mode. Results may include file names and paths from indexed local volumes for clients allowed to query the service. This mode is not ACL-aware and is intended for trusted single-user or developer machines.
```

This warning remains visible until accepted for the current process. Persistent first-run settings are deferred to packaging/settings phases.

## Current Limits

- Production service installation is not part of Phase 07.
- History capture remains disabled by default; the GUI does not automatically record searches or runs.
- Shell extension and installer integration are deferred.
- Content/property indexing and ACL-aware enterprise filtering are not MVP claims.
