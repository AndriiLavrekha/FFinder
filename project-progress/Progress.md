---
runtime_updated: 2026-12-31
gate_implementation: passed
checkpoint_at: 2026-12-31T14:45:23Z
worktree_dirty: false
base_branch: release/0.4.0
base_commit: b0f0052
gate_deploy: passed
gate_review: passed
gate_tests: passing
session_id: f3ed9894-5ad8-4efe-a139-123c9e0c63ba
handoff: interrupted
project: FFinder
progress_schema_version: 1
status: active
path: C:/Users/user/orca/workspaces/FFinder/hearturchin
agent_last_used: Claude Code
provider_last_used: claude-code
model_last_used: claude-opus-5-6
effort_last_used: unknown
updated: 2027-01-01
last_milestone: 0.8.4 signed and published
deployed: true
deployment_url: https://github.com/AndriiLavrekha/FFinder/releases/tag/v0.8.4
sensitivity: normal
commit_progress: true
---

# FFinder

## Resume Snapshot

0.8.4 is public and latest: `main` and the tag `v0.8.4` point to `b0f0052`. It was rebuilt with the fix for the ZIP and conversion tools (`e509020`) and signed again by the user. The README with 17 recordings is online. Public downloads, signature and the README page on GitHub were checked. The first signed 0.8.4 build without the fix is only in the ignored folder `artifacts/0.8.4-unfixed` and was never published. After the release, the build script was changed so that the program no longer contains the Windows user name of the publisher. It takes effect with the next release.

## Current State

Release 0.8.0 is public. New since 0.5.1:

- Several results can be copied, dragged and recycled ([ADR 0012](../docs/adr/0012-file-actions-boundary.md)).
- Space previews a file, and duplicates are compared byte by byte ([ADR 0013](../docs/adr/0013-reading-file-contents-on-request.md)). Code: `preview.rs` and `duplicates.rs` in `crates/ffinder-gui/src`.
- The disk space page is `space.rs` in the same folder. It asks the service for `in:"folder"`.
- Typo correction is in `crates/query-engine/src/typo.rs`. Everyday words are offered as filters in `search_view.rs`.
- Opened files come first. They are kept in the profile, see `recent.rs`.
- The journal position is also saved after 8 MB of changes (`crates/ipc/src/work.rs`).

0.7.0 uses IPC version 9. Upgrade the UI and background program together. Both histories start off. The user chose separate consent with seven days for file changes and 30 days for folder sizes.

New in 0.6.1: the disk space page can show a map (`space_map.rs`, filter `within:`), and saving settings no longer leaves that page. A review of the code then fixed eleven faults, see the last entry of the session log. Two of them could end the window or the background program.

New in 0.6.2: bright colors on the disk space page by type and size, and the page shows what it read in the last hour instead of reading again.

New in 0.6.3: the map has no grey areas, more file types and sizes in its labels.

## Last Session

Published 0.8.4 with the new README, then removed the publisher's user name from future builds.

## Next Action

Let the user update the installed copy from 0.8.3 to 0.8.4, then check it: **Create ZIP** and **Convert images / PDF** on files from a search, the message for `within:Projects` in the window, and exit code 4 on the command line. Ask whether to release 0.8.5 for the removed user name or wait for more changes.

## Remaining Work

System drives have unreadable folders and journals can expire before a restart. Confirm real sign-in, upgrade, sleep and resume, overnight endurance, two-account privacy, peak startup memory and physical GUI behavior. The rare column drag stall was not reproduced. Delayed background saves now remove disk writes from the drag path.

## Done

Phase 21 automatic file list and local qualification.

## Blockers

None. Not tested: tag tools with real tags through MCP, physical window checks and a second Windows account.

## Deployment

Published v0.8.4 as the latest release on 1 January 2027.

## Completion Criteria

- [x] Windows startup choices tested in Settings, portable registration and MSI packaging.

- [x] Phase 00 checks recorded for current implementation work.
- [x] Rust verification path documented in the repository.
- [x] Bounded Phase 01 scaffold compiles and has tests.
- [x] Fresh fmt, clippy, and test verification recorded.
- [x] Baseline checks complete.
- [x] Initial commit exists locally.
- [x] `main` is pushed to `origin`.
- [x] Remote branch verification succeeds.
- [x] Phase 01 Windows API sequence blocker resolved.
- [x] Unsafe-boundary ADR accepted before Windows API code.
- [x] USN_RECORD_V3 parser support implemented and verified before Windows API code.
- [x] Drive-letter discovery and filesystem detection boundary implemented and verified.
- [x] Read-only volume-handle opening and USN journal query boundary implemented and verified.
- [x] Bounded `FSCTL_ENUM_USN_DATA` enumeration boundary implemented and verified.
- [x] Controller reran focused enumeration tests and full Rust verification.
- [x] Pushed bounded enumeration boundary as `c38478e`.
- [x] CLI/path reconstruction integration over the bounded enumeration API.
- [x] Bounded repeated enumeration loop over the batch API.
- [x] Manual elevated bounded scan smoke verified with representative path resolution above zero.
- [x] File and directory counts reported by the Phase 01 CLI scan.
- [x] Phase 03 query parser/search engine MVP implemented, verified, and pushed as `d97b9be`.
- [x] Phase 04 service and IPC foundation implemented and verified through `ServiceCore`, named-pipe transport, identity capture, explicit pipe security descriptor, bounded dev loop, and stable IPC contracts.
- [x] Phase 05 replay-core checkpoint implemented, verified, and pushed as `688cfb1`.
- [x] Phase 05 persisted replay publication implemented, verified, and pushed as `847aa56`.
- [x] Phase 05 dirty replay outcome publication implemented, verified, and pushed as `39044ec`.
- [x] Phase 05 daemon live replay orchestration implemented, verified, and pushed as `c02a2d5`.

## Resume Instructions

Read this snapshot and the release report. Preserve existing worktrees. Use scripts/verify-rust.ps1 for local checks.
