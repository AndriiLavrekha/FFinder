# Known Limitations

Status: pre-alpha release notes input

This document must be reviewed before publishing any release artifact.

## Packaging

- Current artifacts are portable ZIP packages containing one primary executable, `bin/ffinder.exe`, plus the required MSVC runtime DLLs; they do not install a system-wide VC++ runtime.
- MSI installer output is not built yet because the repository does not have an installer project.
- Portable mode does not register a Windows service or add the CLI to PATH by itself; use `ffinder admin service install [--auto-start]` (elevated) and `ffinder admin startup enable` for startup registration, and `ffinder admin service uninstall` / `startup disable` to remove them. There is no bundled uninstaller beyond those commands.
- Current preview artifacts are unsigned unless release metadata states otherwise. Windows may show warnings for unsigned binaries.

## Indexing And Freshness

- The service role watches configured folder roots with thread-hosted watchers and incorporates changes through scheduled reconciliation; rename/delete handling is coarse (a changed root is rescanned rather than patched per event).
- The unified-shell clean-VM smoke (service startup, tray connect, HUD lifecycle, file-detection, authorized shutdown, restart recovery) has not been recorded yet; treat lifecycle claims as locally tested until that evidence exists.
- ReFS is classified as a USN-capable filesystem shape when `FILE_SUPPORTS_USN_JOURNAL` is present, but live ReFS enumeration and manual smoke verification are not implemented yet.
- Offline folder roots are retried with backoff; while a root is offline its results go stale until reconciliation after recovery.
- Live network-share and removable-drive behavior checks remain manual/deferred.

## Security

- ACL-aware search is not implemented.
- The MVP warning states that local system-wide metadata can expose filenames and paths.
- Production service account ACL hardening is deferred until installer work exists.
- No remote API is enabled.

## Search

- Search covers filename/path metadata first.
- Content indexing and property extraction are not part of the MVP.
- Regex mode is available only for bounded filename/path metadata matching. It has parser/evaluator tests and deterministic operation-count gates, but no wall-clock latency or memory budget claims yet.
- Phase 10 local history, bookmarks, saved filters, and file-list export/import have tested data/model, explicit CLI file utility, and explicit GUI profile-file boundaries. The default profile path policy is defined, but automatic GUI profile persistence is not enabled yet.

## Operations

- Clean install, upgrade, and reboot-start behavior is exercised through the admin commands and the manual clean-VM smoke checklist; MSI-based install/upgrade/uninstall tests remain blocked until an installer project exists.
- IPC serving is sequential (one request per connection, single pipe instance); there is no multi-client worker pool.
- The tray offers no global hotkey; showing the HUD requires the tray icon or a second `ffinder tray` invocation.
- Diagnostic bundle export writes a manifest, service-state JSON snapshot, and optional explicit `--include-log` files only. Logs are not discovered automatically; search results and profile data are not captured.
- `diagnostics repair-plan` is read-only action planning only. It does not execute rebuilds, scans, or index repair.
- Performance regression gates currently use deterministic local checks: query-engine operation counts, bounded-regex operation counts, and profile/file-list format roundtrips. Wall-clock latency, memory budgets, live filesystem smoke, and real-hardware benchmark baselines are not published yet.
- Alpha issue triage is currently a local CLI scaffold. It does not integrate with GitHub or any external tracker and does not automatically generate regression tests.
- Public release artifacts must remain draft/manual-review artifacts until the release checklist is complete.
