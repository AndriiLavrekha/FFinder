# Phase 7 Windows qualification

**Decision — private preview only.** The local candidate is unsigned. No installer, external upload or GitHub release was performed. The user requested local tests only, leaving the VM off and the eight-hour test unstarted.

## Candidate identity

- Windows x64 ZIP `FFinder-0.0.0-private-preview.7-windows-x64.zip`
- ZIP SHA-256 `b11a989038a699f0d15b8f4f6aaf1b39a241a9d3247b361620c9e4aa0aec8f36`
- Executable SHA-256 `db3dfa2686c85dbac8daf7ccd376d34aa03fe67fc198c1be453a98edb70ceba5`
- Local working tree based on `39d39c41e339b9d349f79fd1e2aac26132e88565`. The uncommitted changes are part of the build. The base commit alone does not reproduce this ZIP.

## Review and fixes

A separate AI code reviewer inspected the IPC, service host, directory watcher and tray changes read-only and rechecked the fixes. This provides a second code review. It does not constitute a third-party security assessment.

| Finding | Implemented change | Evidence |
| --- | --- | --- |
| An unwind could release storage for pending Windows pipe I/O | An accept guard cancels and drains before the event and operation storage are released. | A forced panic in a pending tick was followed by a successful new connection. |
| Two local service processes could compete for the same index | A host reserves the pipe name and holds an exclusive settings lock before loading configuration. | Tests rejected the same pipe with a second settings path and a second pipe with the same settings. The packaged binary also rejected a separate duplicate process. |
| Directory opens and joins could stall the serving loop | Workers open and retry in the background. Registration requests a catch-up scan. Retiring a worker signals it without waiting on filesystem I/O. | Startup, offline recovery, quiet retirement and live edits passed. |
| Checkpoint writes could trigger repeated rescans | The service compares absolute paths and ASCII case variants without opening directories during notification dispatch. | A watched configuration directory with different capitalization reached a steady generation. |
| A stale status probe could cancel a requested restart | Probe epochs and shutdown acknowledgements separate restart intent from crash recovery. Service transitions request a HUD refresh, deferred if busy. | Controller tests and delayed-control regression tests passed. |
| Stop could be blocked by a rebuild or race search registration | Separate bounded workers handle search, control and cancellation. A local flag suppresses cancelled jobs and early cancellation is retried while the same job remains active. | Tests stopped a negotiating query and sent cancellation during a blocked rebuild and search. |
| Icon restoration failures were silent | The tray retries three times and shows a recovery window if it cannot restore the icon. | An opt-in native test removed its own icon, sent a taskbar-created notification and received a simulated left-click callback. Explorer itself was not restarted. |

## Local evidence

- Formatting and strict Clippy passed. The default workspace suite passed 494 tests and ignored nine. The native tray, short endurance and large-folder tests were also run explicitly.
- Enabled eframe's AccessKit feature for Windows UI Automation. At simulated scales of 100%, 150% and 200% in a 1280 × 800 physical viewport, the named search field, Search and Stop fit the available bounds. Settings tests verified per-folder labels. Windows exposed named controls in the live app, including Rebuild and Remove tied to specific folders. Keyboard search returned the fixture, and a rebuild invoked through its accessibility name completed.
- The production-schedule [short workload](../crates/ffinder-service-host/tests/folder_endurance.rs) completed 13 cycles in 78 seconds with 834 client searches. Three clients matched all 216 paths across nine roots at each convergence checkpoint. Worst convergence was 6.193 seconds. This does not establish overnight memory stability.
- The [large-folder harness](../crates/ffinder-service-host/tests/folder_baseline.rs) measured first status at 11 ms, first indexed result at 3.430 s, warm p95 at 16.268 ms and refresh p95 at 16.348 ms. One rename became visible after 4.650 s. Initial indexing and rename were slower than the previous Phase 4 sample. These are individual runs, not stable performance limits. Entry 100,001 triggered partial coverage and retained the last full-scan summary. The earlier extracted depth-65 check passed again.
- The ZIP passed hash and extraction checks, settings creation, UTC date filtering, folder removal and clean shutdown. Phase 6 → Phase 7 → Phase 6 retained both settings hashes, a readable saved filter and the expected search result.
- The [release workflow](../.github/workflows/release.yml) now passes versions as data. The [packager](../scripts/package-release.ps1) validates them before staging and records checksums for the ZIP and metadata. No usable signing certificate was present in the Windows user or machine stores. The negative signing test rejected an unsigned fixture. A valid signed artifact, timestamp and CI execution remain untested.

## Remaining release gates

1. Use the [release checklist](24_alpha_release_checklist.md) for two-account isolation, clean-machine startup, login registration, direct notification area clicks, actual Explorer restart, physical mixed-DPI displays and assistive-technology testing. Verify Stop with a live long-running GUI query. Simulated tests do not establish those outcomes.
2. Run the [eight-hour workload](34_v1_baseline_results.md) only when authorized. Check working set, convergence and shutdown. Test slow or unavailable storage independently. A blocked OS directory open can outlive host shutdown in a process which remains alive. Avoid watching the settings directory through short names, junction aliases or unusual case mappings.
3. Obtain human security sign-off, freeze the reviewed source revision and build a signed, timestamped executable through the [publisher workflow](15_release_distribution.md). Re-run packaging, extraction and rollback on that exact artifact. Do not reuse the hashes above after rebuilding or signing.
