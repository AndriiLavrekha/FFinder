# Known Limitations

Status: pre-alpha release notes input

This document must be reviewed before publishing any release artifact.

## Packaging

- Release packaging produces a per-machine MSI (`FFinder-<version>-windows-x64.msi`) with tick-box configuration (service, auto-start, tray at login, PATH, shortcut) and a portable ZIP, both containing one primary executable, `bin/ffinder.exe`, plus the required MSVC runtime DLLs; neither installs a system-wide VC++ runtime.
- The MSI and ZIP are unsigned; Windows may warn on unsigned binaries. Verify against `SHA256SUMS.txt`.
- The MSI is per-machine only (no per-user scope) and registers the tray at login only for the installing user; other users run `ffinder admin startup enable`. There is no bootstrapper/bundle — a single MSI.
- Portable ZIP mode does not register a service or add the CLI to PATH by itself; use `ffinder admin service install [--auto-start]` (elevated) and `ffinder admin startup enable`, and the matching `uninstall`/`disable` to remove them.
- Building the MSI requires the WiX v5 CLI (`dotnet tool install --global wix --version 5.0.2` plus the UI and Util extensions) on the build machine; `package-release.ps1 -NoMsi` builds the ZIP only.

## Indexing And Freshness

- The service role watches configured folder roots with thread-hosted watchers and incorporates changes through scheduled reconciliation. A poll's events are coalesced per root before dispatch: repeated events for one path collapse to a single change, so a burst of writes to one file no longer costs one service round-trip per event. Renames still force a full-root rescan rather than being patched per event, because Windows reports a rename's old and new name under the same action kind and the pair cannot be resolved from the event stream alone.
- A watcher batch that cannot be trusted escalates that one root — and only that root — to a full rescan: buffer overflow, an offline or online transition, an ambiguous rename, a path that does not lie under the configured root, an unconfigured root id, or a poll that exceeded the per-poll event limit. The last case previously returned an error and left the root marked fresh, which claimed a freshness the service could not back up once events had been dropped.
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

- Clean install, upgrade, and reboot-start behavior is exercised through the admin commands and the manual clean-VM smoke checklist. The MSI installer exists; install, upgrade, and uninstall evidence on a clean machine is still outstanding.
- IPC serving admits up to 64 active local connections and 128 queued requests. A request that arrives while both limits are full receives a framed overload response. There is no remote transport.
- The tray offers no global hotkey; showing the HUD requires the tray icon or a second `ffinder tray` invocation.
- Diagnostic bundle export writes a manifest, service-state JSON snapshot, and optional explicit `--include-log` files only. Logs are not discovered automatically; search results and profile data are not captured.
- `diagnostics repair-plan` is read-only action planning only. It does not execute rebuilds, scans, or index repair.
- Performance regression gates currently use deterministic local checks: query-engine operation counts, bounded-regex operation counts, and profile/file-list format roundtrips. Wall-clock latency, memory budgets, live filesystem smoke, and real-hardware benchmark baselines are not published yet.
- Alpha issue triage is currently a local CLI scaffold. It does not integrate with GitHub or any external tracker and does not automatically generate regression tests.
- Public release artifacts must remain draft/manual-review artifacts until the release checklist is complete.
