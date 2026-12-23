# FFinder release readiness

Reviewed 2026-12-21 at `39d39c4` on Windows. **Hold public distribution.** A useful first release is local folder search for one Windows user. Keep machine-wide indexing opt-in and gated separately. The current preview targets private per-user search.

## Implementation update

The findings below describe the reviewed commit. R1 and R2 now have permanent regressions. R3 uses private pipes, peer verification, owner-only permissions and per-user settings. A second-account test and review of [ADR 0006](adr/0006-private-pipe-ownership.md) remain open. R4 is deferred to any future installed release. Machine service startup and installation are disabled.

Phase 3 moved folder scans, replacement builds and query evaluation off the serving thread. Added active cancellation, bounded pending work, UTC dates and coverage reporting. Startup waits for registration of the first watcher read.

Phase 4 bounded client frame waits, reduced index memory, fixed Windows drive path separators and persisted last-complete scan summaries. The isolated Windows tray test reproduced a hidden window failing to reopen. After a hidden-window timer fix, two close and relaunch cycles preserved the query, focus and result. The test did not cover clicking Stop during a long GUI search, upgrade, multi-account isolation or a clean machine. The VM stayed off.

Phase 5 adds a dedicated tray icon, interactive default launch, tray Diagnostics and background folder removal. IPC version 3 includes indexed result metadata. Older request formats are retained. The local release build opened search, registered its tray icon, displayed real file metadata, reopened with its query and result and reused the running service after tray relaunch. Direct icon clicks and Explorer restart recovery need a manual check.

See [measurements and the overnight command](34_v1_baseline_results.md) and the [release checklist](24_alpha_release_checklist.md). Public distribution remains on hold pending clean-machine and cross-account checks, independent security review, longer endurance evidence and rollback verification.

The optimized ZIP passed a local checksum, extraction, service startup, CLI add, search and shutdown check with an isolated LOCALAPPDATA directory. The background process exited with code 0. This same-account check does not exercise a second Windows user or the tray UI.

## Phase 21 file browsing

See [live file list](50_live_file_list.md) for path ordering, first-scan previews, scrolling and automated qualification.

## Phase 20 publisher readiness

See the [review handoff](49_publisher_readiness.md). Human approval and trusted publisher signing are pending. A private ZIP and a successful automated signature check are insufficient to authorize public distribution.

## Phase 19 local endurance qualification

See [endurance and resource measurements](48_endurance_and_resources.md) for the multi-root workload, idle interval and before-and-after restart checks. Testing uses the Preview 18 application binary.

## Phase 18 local preview

See [distinct executable upgrade and repair](47_upgrade_and_repair.md) for the live Windows Installer sequence, failure recovery and remaining release limits.

## Phase 17 local preview

See [login startup and lifecycle qualification](46_installer_lifecycle.md) for per-user feature ownership, read-only preflight and the separate disposable guest test.

## Phase 16 local preview

See [installer and dependency checks](45_installer_readiness.md). The machine-wide fixture discussed in the original findings has been retired. The replacement is a per-user database fixture. Real Windows Installer lifecycle tests remain open.

## Phase 15 local preview

See [desktop usability and accessibility](44_desktop_qualification.md) for the isolated Windows checks, keyboard and zoom fixes, and outstanding assistive technology tests.

## Phase 14 local preview

See [Reindex and larger indexes](43_reindex_and_scale.md) for all-location cleanup, memory estimates and the synthetic two-million-row test.

## Phase 13 local preview

See [drive setup and performance](42_setup_and_performance.md) for user choices, exclusions, partial coverage and short local measurements.

## Phase 12 local preview

See [local security and compatibility checks](41_local_security_and_compatibility.md) for the cache policy upgrade, rollback procedure and remaining privacy checks.

## Phase 11 local preview

See [crash recovery](40_crash_recovery.md) for restart, storage fault and cleanup evidence. Preview 11 remains private and unsigned.

## Phase 10 local preview

See [folder indexing and persistence](39_index_scalability_and_persistence.md) for the new coverage limits, user cache controls, privacy policy and measured startup times. Preview 10 remains unsigned and private.

## Phase 7 local qualification

See [the qualification report](38_phase7_qualification.md) for the separate code review, local tests and outstanding gates. This is an unsigned private preview.

## Phase 6 local review

See [GUI findings, security review and remaining checks](37_phase6_validation.md). The preview is still unsigned and local. The clean-machine, independent review and overnight gates remain open.

## Local candidate review, private-preview.5

The Windows release build passed formatting, strict Clippy and 473 tests. Eight tests were ignored by default. The release packaging test passed. The extracted ZIP passed checksum, isolated configuration, UTC date filtering, depth 65, removal and shutdown checks. An isolated sequence with the previous ZIP, this ZIP and the previous ZIP again returned the same synthetic filename and unchanged root configuration hash. This does not cover restoring startup registration or a real user's preferences.

The IPC review covered bounds before collection allocation, per-request response versioning and long search pages. A version 2 client received a legacy result. A page that exceeded the 64 KiB limit previously dropped the connection. The server now shortens the page and reports the next offset. The tray review changed callback state ownership to the window thread and checked module resource loading and shutdown intent. The watcher still relies on drained Windows cancellation before releasing buffers. These are implementation checks by the author. Independent review remains open.

The local desktop tool could reach the search window but not the Windows notification area. Check physical icon clicks, context menu, Explorer restart and display scaling before sign-off. The manual [checklist](24_alpha_release_checklist.md) and [rollback instructions](22_admin_guide.md) apply to the exact candidate being published.

## Evidence at the original review

- `scripts/verify-rust.ps1` passed formatting, Clippy with warnings denied and 450 tests. `scripts/test-release-packaging.ps1` passed ZIP and WiX 5.0.2 database checks. It stages a fake executable with `-SkipBuild` (lines 43, 118). Neither result establishes that Windows can start the installed service.
- Two temporary probes linked against the tested Rust libraries reproduced R1 and R2 below. The other findings come from source review. No installation, privilege changes, real upgrade, live multi-account test or performance measurement was performed.
- Preserve the existing IPC identity capture, malformed-client isolation and deterministic regression suite. Add tests that exercise the production host with real settings changes. A lower-level test can pass while the host discards its error.

## Release blockers

### R1. Automatic refresh can stop indefinitely

**Reproduced.** [Production limits and host](../crates/ffinder-service-host/src/lib.rs#L1110) allow four scheduled roots per tick. The [scheduler](../crates/daemon/src/lib.rs#L1078) makes all roots due at zero and rejects the entire batch if more than four are due. The host ignores the error at line 1252. With five IDs, interval 150 and budget four, dispatch returned `DueRootLimitExceeded` at ticks 0, 1, 150 and 300. Event-driven refresh may still work. Missed events lose their periodic recovery path.

Separately, the host snapshots roots once at startup (lines 1176–1220). [Adding a root](../crates/ipc/src/lib.rs#L861) persists it as scan-required. No running host code enrolls it for scheduled scans or watching. Removing a root leaves its old worker alive. Starting with an empty configuration is especially important for new users.

**Fix first.** Have the host track current root IDs and paths after successful edits. Stop removed or replaced workers, enqueue initial scans and process the oldest due roots up to budget. Reschedule only attempted roots, surface failures and avoid repeating startup scans on tick zero.

**Regression tests** — Start empty, add a root, create and rename a file, search, remove, then reuse the ID for another path. Require correct results without restarting. With watchers unavailable and 5 then 9 roots, require every root attempted within 2 then 3 ticks, including when one scan fails.

### R2. Failed settings writes leave contradictory state

**Reproduced.** [Add and remove](../crates/ipc/src/lib.rs#L861) mutate the store before persistence. Opening with an absent config, creating a directory at that filename and adding a root returned `PermissionDenied`. After removing the directory, retry returned `AlreadyExists` while the root list was empty and the file absent. A later successful edit can persist the failed change. [Direct overwrite](../crates/ipc/src/lib.rs#L1192) also risks truncation on interrupted writes.

Stage a candidate store, write and flush a sibling temporary file, replace the destination atomically, then publish the new state. Test add and remove under forced write and replacement failures. Check list, search, retry, unrelated edits and restart against the last committed state.

### R3. Machine service and user trust boundaries disagree

The [installer](../installer/Package.wxs#L38) defaults to a LocalSystem service. The [pipe policy](../crates/ipc/src/lib.rs#L1865) includes authenticated users. [Request dispatch](../crates/ipc/src/lib.rs#L691) checks administrator status for shutdown but does not apply equivalent authorization to root changes or limit searches by caller. The [security model](25_security_model.md) explicitly accepts shared metadata in trusted previews. That assumption needs a deliberate decision before a general release.

Prefer a same-user process, user-private pipe and per-user settings for the first release. Verify isolation even in portable mode, which also defaults to [ProgramData](../crates/ffinder-service-host/src/lib.rs#L1537). If shipping shared service mode, restrict administration, keep internal watcher events private, define who can see results, and enforce that policy before returning metadata. Verify with two standard accounts and an administrator using synthetic files. Confirm that denied requests leave configuration and visible results unchanged.

### R4. MSI service registration violates a Windows Installer requirement

The [executable](../installer/Package.wxs#L77) belongs to FfinderExe. Both [service components](../installer/Package.wxs#L123) have registry key paths. Microsoft [requires the service executable as the installing component's KeyPath](https://learn.microsoft.com/en-us/windows/win32/msi/serviceinstall-table#columns). The [database check](../scripts/inspect-msi-database.ps1#L59) checks name, start type and arguments only. This is a confirmed authoring defect. The exact installation failure remains unobserved.

Restructure service registration around the executable component, preserving optional service and start mode choices. Verify ServiceInstall → Component → File and assert the owning file is ffinder.exe. On a clean VM, test default, demand and disabled installs, check the registered image path and arguments, then start, search, reboot, upgrade, repair and uninstall. Verify the disabled option leaves no service.

## Stability work before calling the release reliable

| Priority | Evidence and consequence | Acceptance test |
| --- | --- | --- |
| High | [Host ticks](../crates/ffinder-service-host/src/lib.rs#L1222) run synchronous [scans](../crates/ipc/src/lib.rs#L1017) and clone the whole corpus to rebuild search after each root (line 1135). The [watcher queue](../crates/daemon/src/lib.rs#L453) is unbounded. Slow scans can delay search and stop while changes accumulate. | Bound pending work per root, collapse overflow to a dirty flag, scan outside the serving loop and publish complete generations. During a sustained change burst measure memory, search latency, stop time and eventual agreement with a fresh scan. |
| High | [Folder scans](../crates/folder-index/src/lib.rs#L322) cap entries at 100,000 and depth at 64. Depth exits silently at line 464. [Publication](../crates/ipc/src/lib.rs#L1043) replaces prior documents even on limited or offline reports. Successful and limited scans both map to stale (line 1150). | Test 100,001 entries, depth 65, unreadable subtrees and unplug/reconnect. Show partial coverage explicitly. Decide whether offline rows disappear or remain marked stale and align UI and docs. |
| High | [Folder dates](../crates/folder-index/src/lib.rs#L533) are always 19700101. [Date predicates](../crates/query-engine/src/lib.rs#L987) evaluate that value as real. Each root also starts item IDs at 1. | Use actual modification dates with documented timezone semantics or disable unsupported predicates. Test two known dates and ensure actions distinguish equal numeric IDs from different roots. ID misuse remains unverified. |
| High | [Search cancellation](../crates/ipc/src/lib.rs#L757) retains IDs after success and parse failure. Cancel removes a string while evaluation uses a separate token. Sequential dispatch cannot interrupt an ongoing query. | Tie cancellation to active work, clean up every exit and verify bounded state after 10,000 distinct requests. Until supported, avoid acknowledging completed work as cancelled. |
| Before upgrade testing | [Packaging](../scripts/package-release.ps1#L143) maps preview.1, preview.2 and final for one base version to the same numeric MSI version. [MajorUpgrade](../installer/Package.wxs#L34) has no explicit same-version policy. | Assign increasing installer versions and test preview-to-preview, preview-to-final and blocked downgrade with settings preserved. |

## Release sequence and evidence

1. **Correctness first.** Land R1 and R2 with permanent regressions. Add the planned Task 8 diagnostics here. Record last successful complete scan, last failure, pending work and coverage by root without logging paths or queries.
2. **Choose the distribution boundary.** Resolve R3 before inviting external testers. Keep the MSI out of distribution until R4 passes. Test a real release ZIP as a standard user with no prior FFinder installation or developer tools.
3. **Prove reliability.** Compare search results to a reference file tree after edits, restart and interrupted saves. Run an overnight churn and idle test on named hardware. Record p95 search and refresh latency, peak and final working set, stop duration and mismatches. Suggested initial goals for 100,000 local entries are p95 warm search under 150 ms, changes visible within 10 seconds under light load, stop within 5 seconds and zero unexplained mismatches after convergence. Calibrate with measurements. [Existing baseline](34_v1_baseline_results.md) measures deterministic checks.
4. **Publish only the tested scope.** Align [README](../README.md), [limitations](26_known_limitations.md) and [alpha checklist](24_alpha_release_checklist.md). The checklist invokes `-NoMsi` but expects an MSI. Separate ZIP and MSI gates. Attach exact commit, OS, artifact hashes, signing status, test results and rollback steps. Keep NTFS journal replay, ReFS, network shares and ACL-aware search outside release claims until verified end to end.
