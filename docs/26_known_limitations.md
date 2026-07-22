# Known Limitations

Status: pre-alpha release notes input

This document must be reviewed before publishing any release artifact.

## Packaging

- Current Phase 09 artifacts are portable ZIP packages.
- Portable packages bundle the required MSVC runtime DLLs in `bin/`; they do not install a system-wide VC++ runtime.
- MSI installer output is not built yet because the repository does not have an installer project or production Service Control Manager lifecycle.
- Portable mode includes `ffinder-service-host.exe` for explicit foreground service-host testing, but does not register a Windows service, add the CLI to PATH, configure startup, or manage uninstall.
- Current preview artifacts are unsigned unless release metadata states otherwise. Windows may show warnings for unsigned binaries.

## Indexing And Freshness

- NTFS enumeration and replay boundaries exist, and portable service-host IPC hosting exists, but production Service Control Manager lifecycle is not complete.
- ReFS is classified as a USN-capable filesystem shape when `FILE_SUPPORTS_USN_JOURNAL` is present, but live ReFS enumeration and manual smoke verification are not implemented yet.
- Folder fallback has scanner/model, persistent root mutation, explicit rebuild, watcher-event intake, and forced reconciliation contracts, but production OS watcher hosting and a periodic scheduler are not packaged yet.
- Offline/stale states are surfaced, but folder fallback roots should still be treated as stale unless a future watcher baseline can prove freshness.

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

- Clean install, upgrade, uninstall, and reboot-start service tests are not executable until a production installer exists.
- Diagnostic bundle export writes a manifest, service-state JSON snapshot, and optional explicit `--include-log` files only. Logs are not discovered automatically; search results and profile data are not captured.
- `diagnostics repair-plan` is read-only action planning only. It does not execute rebuilds, scans, or index repair.
- Performance regression gates currently use deterministic local checks: query-engine operation counts, bounded-regex operation counts, and profile/file-list format roundtrips. Wall-clock latency, memory budgets, live filesystem smoke, and real-hardware benchmark baselines are not published yet.
- Alpha issue triage is currently a local CLI scaffold. It does not integrate with GitHub or any external tracker and does not automatically generate regression tests.
- Public release artifacts must remain draft/manual-review artifacts until the release checklist is complete.
