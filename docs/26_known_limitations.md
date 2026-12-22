# Known Limitations

Status: pre-alpha release notes input

This document must be reviewed before publishing any release artifact.

## Packaging

- The unsigned portable ZIP includes the runtime DLLs. Verify the checksum before running it. Only per-user mode is supported. No MSI ships with this preview. Machine service installation and startup are disabled.
- Login startup is optional and applies to the current account. Shared root lists are not imported.

## Indexing And Freshness

- The service role watches configured folder roots with thread-hosted watchers and incorporates changes through scheduled reconciliation. A poll's events are coalesced per root before dispatch: repeated events for one path collapse to a single change, so a burst of writes to one file no longer costs one service round-trip per event. Renames still force a full-root rescan rather than being patched per event, because Windows reports a rename's old and new name under the same action kind and the pair cannot be resolved from the event stream alone.
- A watcher batch that cannot be trusted escalates that one root — and only that root — to a full rescan: buffer overflow, an offline or online transition, an ambiguous rename, a path that does not lie under the configured root, an unconfigured root id, or a poll that exceeded the per-poll event limit. The last case previously returned an error and left the root marked fresh, which claimed a freshness the service could not back up once events had been dropped.
- The unified-shell clean-VM smoke (service startup, tray connect, HUD lifecycle, file-detection, authorized shutdown, restart recovery) has not been recorded yet; treat lifecycle claims as locally tested until that evidence exists.
- ReFS is classified as a USN-capable filesystem shape when `FILE_SUPPORTS_USN_JOURNAL` is present, but live ReFS enumeration and manual smoke verification are not implemented yet.
- A missing root can lose its visible rows until recovery. Failed traversals retain previous rows. Limits of 100,000 entries or 64 directory levels can yield partial results. A saved last-successful scan summary is historical and does not guarantee current coverage.
- Live network-share and removable-drive behavior checks remain manual/deferred.

## Security

- ACL-aware search is not implemented.
- Processes under the same Windows account can see indexed filenames and paths. Use a standard account.
- No remote API is enabled.

## Search

- Search covers filename/path metadata first.
- Content indexing and property extraction are not part of the MVP.
- Regex mode is available only for bounded filename/path metadata matching. It has parser/evaluator tests and deterministic operation-count gates, but no wall-clock latency or memory budget claims yet.
- The GUI saves its preferences under the current user profile. This does not enable automatic search history.

## Operations

- Clean-machine startup, two-account isolation, upgrade and rollback still need release evidence.
- The background server accepts four outstanding client jobs and reserves a control connection. Frame transfers remain serial with a 350 ms budget per frame. A stream of slow clients can delay requests. Folder removal builds its replacement generation in the background. The prior generation remains searchable until the change commits.
- The tray offers no global hotkey. Open the executable again to restore the HUD if the icon is hidden. After prolonged Explorer downtime, the fallback window may ask you to restart the tray.
- Checkpoint notification matching handles relative settings paths and ordinary Windows case differences. Short names, junction aliases and unusual case mappings can still produce unnecessary rescans. Avoid indexing the configuration directory through an alias.
- Diagnostic bundle export writes a manifest, service-state JSON snapshot, and optional explicit `--include-log` files only. Logs are not discovered automatically; search results and profile data are not captured.
- `diagnostics repair-plan` is read-only action planning only. It does not execute rebuilds, scans, or index repair.
- Local measurements cover a flat 100,000-file folder and short churn across nine roots. Full UI latency, overnight stability and other machines remain unverified. Older IPC clients receive legacy result rows without metadata.
- Alpha issue triage is currently a local CLI scaffold. It does not integrate with GitHub or any external tracker and does not automatically generate regression tests.
- Public release artifacts must remain draft/manual-review artifacts until the release checklist is complete.
