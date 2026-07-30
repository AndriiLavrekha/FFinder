# FFinder User Guide

Status: pre-alpha packaging guide

FFinder is a local Windows file metadata search project. Current builds are preview artifacts for testing the CLI, GUI, IPC, and metadata-indexing boundaries. They are not production or enterprise releases.

## MSI Installer (recommended)

`FFinder-<version>-windows-x64.msi` is the recommended install. Double-click
it (or run `msiexec /i FFinder-<version>-windows-x64.msi`), accept the UAC
prompt, and use the configuration page to tick what you want:

- install the background service and start it automatically at boot;
- start the FFinder tray at login;
- add FFinder to the system PATH;
- create a Start-menu shortcut;
- launch the tray immediately when setup finishes.

Uninstall from Settings > Apps or `msiexec /x`. The MSI is unsigned, so
Windows may warn; verify it against `SHA256SUMS.txt`. Admin/silent-install
details are in `docs/22_admin_guide.md`.

## Portable ZIP

The portable package (no installer) contains:

- `bin/ffinder.exe` — the single unified executable: CLI, tray + search window, and the background service role (see `docs/35_unified_app_shell.md`);
- the required MSVC runtime DLLs beside the executable;
- license, notice, security, release notes, and operational documentation.

To try a portable build:

1. Extract `FFinder-<version>-windows-x64.zip` to a local folder.
2. Open PowerShell in the extracted folder.
3. Run `.\bin\ffinder.exe tray` — the tray icon appears, and in portable mode the tray starts the background service for you automatically.
4. Click the tray icon (or run `.\bin\ffinder.exe tray` again) to open the search window. Closing the window hides it; the tray and the service keep running.
5. Optional: `.\bin\ffinder.exe admin startup enable` makes the tray start at your next login. `.\bin\ffinder.exe gui` opens a plain window without a tray.

To stop the background service explicitly, use the tray's "Shut down server" entry or `.\bin\ffinder.exe admin shutdown` (same user for the portable service; elevated for an installed service).

## Searching

The CLI search command is:

```powershell
.\bin\ffinder.exe search "src ext:rs" --limit 50 --output human
```

The GUI provides a search box, result table, status display, settings/diagnostics surface, and explicit local system-wide metadata warning. If the service is not available, CLI and GUI clients show service-unavailable messaging rather than indexing directly.

Regex matching is available for filename/path metadata through an explicit `regex:` query term:

```powershell
.\bin\ffinder.exe search "regex:^report-[0-9]+\.txt$ type:file" --timeout-ms 1000 --output json
```

Regex patterns are capped at 128 bytes, parsed before evaluation, and remain cancellable through timeout or Ctrl+C. Regex mode does not search file contents.

### Keyboard Shortcuts

In the results list: `Down`/`Up` move the highlight, `Enter` opens the
highlighted file, `Ctrl+Enter` opens its containing folder, and `Ctrl+C`
copies its path. `Enter` while typing in the search box still starts the
search. Failures are shown beneath the results rather than failing silently.

Hiding the search window keeps your results and highlight; reopening it from
the tray puts the caret back in the search box.

## Folder Roots

Folder fallback state can be inspected with:

```powershell
.\bin\ffinder.exe folders --output human
```

The Settings view can add a root (choose a unique root ID and folder path),
remove a root, refresh the service-reported list, and explicitly rebuild one
root. These controls only send the existing local-service IPC requests; they
do not edit configuration or scan folders from the GUI process. Root actions
are unavailable while the service is disconnected, and errors explain whether
to reconnect, refresh/correct the input, or verify permissions before retrying.

The service returns each root's `freshness` and optional detail text. `stale`
and `offline` are retained verbatim so a reason such as a watcher overflow or
an unavailable share remains visible. The service does not yet persist a last
successful-reconcile timestamp, so the GUI intentionally does not invent one;
a service-authoritative health timeline is scheduled for the diagnostics work.

A `stale` or `offline` root raises a per-root advisory naming that root and its
safe next action — rebuild the root, or reconnect the drive/share or remove the
root. Advisories are separate from the connection banner: one offline root does
not put the whole session into a disconnected state, and search over the other
roots keeps working.

## Diagnostics

Use the CLI diagnostics command for a combined read-only service-health snapshot:

```powershell
.\bin\ffinder.exe diagnostics collect --output json
```

This reports service health, volume freshness, dirty reasons, folder-root state, generation, and client SID.

To print a read-only repair plan:

```powershell
.\bin\ffinder.exe diagnostics repair-plan --output json
```

The plan recommends operator actions from service status, such as rebuilding a volume or rescanning a stale folder root. It does not execute the action.

To write a minimal support bundle:

```powershell
.\bin\ffinder.exe diagnostics bundle .\ffinder-support-bundle --output json
```

The bundle contains `FFINDER-DIAGNOSTICS.txt` and `service-state.json`. Add explicit logs only when you choose the file:

```powershell
.\bin\ffinder.exe diagnostics bundle .\ffinder-support-bundle --include-log .\ffinder-service.log --output json
```

Each included log must be a regular file no larger than 1 MiB. The command does not repair indexes, include search results, discover logs automatically, read local profile files, or enable telemetry.

## Local Profile Data

Phase 10 adds a project-owned data boundary for optional local history, saved filters, bookmarks, and file-list export/import. The CLI can read and write explicit local profile files:

```powershell
.\bin\ffinder.exe profile default-path --output json
.\bin\ffinder.exe profile record-search .\profile.ffprofile "src ext:rs" --history-limit 20 --output json
.\bin\ffinder.exe profile add-filter .\profile.ffprofile "Rust sources" "ext:rs path:src" --output json
.\bin\ffinder.exe profile add-bookmark .\profile.ffprofile "Workspace" "D:\depot\FFinder" --output json
.\bin\ffinder.exe profile show .\profile.ffprofile --output json
```

The default profile path policy is `%LOCALAPPDATA%\FFinder\profile.ffprofile`. Reporting that path does not create the file or enable automatic history capture.

File-list export/import uses a separate project-owned text format:

```powershell
.\bin\ffinder.exe file-list export .\files.fflist --source manual "D:\depot\FFinder\Cargo.toml" --output json
.\bin\ffinder.exe file-list import .\files.fflist --output json
```

These commands operate on explicit local files only. The GUI Settings view also uses the same profile format. At startup, the tray/HUD and plain GUI resolve `%LOCALAPPDATA%\FFinder\profile.ffprofile` when no profile path has been chosen; if that file exists it is loaded. The visible Settings path remains editable for a different local profile.

The GUI persists only local presentation preferences: selected HUD panel, accepted metadata notice, window placement and size after a user move/resize, result sort and column visibility/width, saved filters, and bookmarks. It preserves the existing history-disabled default and does not automatically record searches or runs. Search results, IPC replies, service state, and credentials are never written to the profile. Preference changes are written atomically after the user action, not while the interface merely repaints.

Profiles written by current builds use `FFINDER-USER-PROFILE\t2`. Existing version 1 profiles load with deterministic GUI defaults (Search panel, default visible columns and widths, no saved sort or geometry, and history disabled unless the v1 profile enabled it); they are upgraded when next saved. Invalid or unsupported profiles are left unchanged and reported in Settings rather than replacing the active GUI preferences.

To reset GUI preferences, exit the tray or plain GUI, delete `%LOCALAPPDATA%\FFinder\profile.ffprofile`, then start FFinder again. To recover a custom profile, select its path in Settings and use **Load** after correcting or restoring it. Resetting this local file does not stop the service, alter indexed roots, or delete the index.

## Alpha Issue Triage

Phase 10 includes a local alpha feedback triage helper:

```powershell
.\bin\ffinder.exe alpha-triage summarize --issue A-1 correctness critical "query returns stale deleted rows" --issue A-2 ux medium "diagnostics label is unclear" --output json
```

Use this to summarize issue counts by `correctness`, `performance`, `ux`, `packaging`, and `feature`. The command reports whether high-priority correctness, performance, or packaging issues block a V1 candidate. It does not fetch remote issues or write local issue state.

## V1 Regression Check

Phase 10 includes a local deterministic regression check:

```powershell
.\bin\ffinder.exe v1-regression check --output json
```

This checks query/regex operation-count budgets and project-owned profile/file-list format roundtrips. It does not contact the service, run live filesystem tests, execute repairs, or replace full release verification.

## Checksums

Every package should ship with `SHA256SUMS.txt`. Verify the portable ZIP before use:

```powershell
Get-FileHash .\FFinder-<version>-windows-x64.zip -Algorithm SHA256
Get-Content .\SHA256SUMS.txt
```

The hash from `Get-FileHash` should match the corresponding line in `SHA256SUMS.txt`.
