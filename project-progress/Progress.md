---
gate_implementation: in-progress
checkpoint_at: 2026-12-23T12:52:57Z
worktree_dirty: true
base_branch: release/0.4.0
base_commit: 9129093
gate_deploy: blocked
gate_review: in-progress
gate_tests: done
session_id: 779736fa-9454-45b7-b41b-0b12430df1a6
handoff: interrupted
project: FFinder
progress_schema_version: 1
status: active
path: C:/Users/user/orca/workspaces/FFinder/hearturchin
agent_last_used: Claude Code
provider_last_used: claude
model_last_used: claude-opus-5-6
effort_last_used: unknown
updated: 2026-12-24
last_milestone: Disk space map without grey areas
deployed: false
deployment_url:
sensitivity: normal
commit_progress: true
---

# FFinder

## Resume Snapshot

The repository is public with rewritten history. The earlier repository is a private archive. FFinder can install signed updates. See [ADR 0007](../docs/adr/0007-update-notice-and-release-signing.md) and [publishing an update](../docs/15_release_distribution.md). The window draws with Direct3D 12, see [ADR 0008](../docs/adr/0008-direct3d-window-drawing.md).

Release 0.6.2 is public, from `release/0.4.0`. Since 0.4.4, the change journal replaces repeated full scans ([ADR 0009](../docs/adr/0009-change-journal-without-administrator-rights.md)), the index is compact enough for three large drives ([ADR 0010](../docs/adr/0010-compact-in-memory-index.md)), and full scans read folders on several threads.

Since 0.4.5, a start loads the saved index and reads the change journal from the saved position instead of scanning ([ADR 0011](../docs/adr/0011-saved-index-with-journal-position.md)). The README has a one-line PowerShell install that runs `scripts/install.ps1` from public `main`.

Release 0.4.6 contains the redesigned window. GitHub checks with a newer Rust than this PC has (1.100 and 1.96), so run clippy with the newest stable version before asking for a signature.

## Current State

Release 0.6.2 is public and signed. New since 0.5.1:

- Several results can be copied, dragged and recycled ([ADR 0012](../docs/adr/0012-file-actions-boundary.md)).
- Space previews a file, and duplicates are compared byte by byte ([ADR 0013](../docs/adr/0013-reading-file-contents-on-request.md)). Code: `preview.rs` and `duplicates.rs` in `crates/ffinder-gui/src`.
- The disk space page is `space.rs` in the same folder. It asks the service for `in:"folder"`.
- Typo correction is in `crates/query-engine/src/typo.rs`. Everyday words are offered as filters in `search_view.rs`.
- Opened files come first. They are kept in the profile, see `recent.rs`.
- The journal position is also saved after 8 MB of changes (`crates/ipc/src/work.rs`).

The IPC protocol is version 8.

New in 0.6.1: the disk space page can show a map (`space_map.rs`, filter `within:`), and saving settings no longer leaves that page. A review of the code then fixed eleven faults, see the last entry of the session log. Two of them could end the window or the background program.

New in 0.6.2: bright colors on the disk space page by type and size, and the page shows what it read in the last hour instead of reading again.

Committed after 0.6.2, not pushed: the map has no grey areas, more file types and sizes in its labels.

## Last Session

Built the eight points that the user approved for 0.6.0. All tests, clippy with Rust 1.96 and 1.100.1, and the packaging check pass. An end-to-end test sends the new requests to the real service process. The pages were checked in screenshots with made-up files. Windows made real PNG and JPEG previews in 0.1 to 0.2 seconds. On two million made-up files, a typo correction takes 0.6 seconds in all.

`setup_commits_locations_and_exclusions_together_across_restart` failed once while three groups of tests ran at the same time, at the first request to a new process. It passed in every later run.

## Next Action

Ask whether to push and publish 0.6.3 with the easier map; the user signs. Ask them to open a file with a comma in its path, because Explorer was not started in tests. Ask them to drag files out with a mouse and to paste copied files, because neither was tested. Ask whether Ctrl+Alt+F brings the window to the front over other programs. The user uploads `assets/social-preview.png` in the GitHub settings. Never push branches of the private archive to the public repository. In the private archive, this work is on `release/0.4.0`; its `main` has an unrelated history.

## Remaining Work

System drives always have unreadable folders, so their coverage shows as partial. A busy C: fills its 32 MB change journal in about half an hour, so a start after a longer time without FFinder needs a full scan. A drive without a journal gets two scans at each start, the second one from the watcher catch-up. A rare 2.4 second stall while dragging a column has no known cause. Also open: start time right after a reboot, the daily scan, prolonged endurance, human security review, two-account privacy, physical GUI checks and trusted signing.

## Done

Phase 21 automatic file list and local qualification.

## Blockers

Human security review and a Windows code signing certificate remain pending.

## Deployment

Published as GitHub release v0.6.0.

## Completion Criteria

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
