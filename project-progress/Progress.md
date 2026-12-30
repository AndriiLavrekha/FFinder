---
runtime_updated: 2026-12-29
gate_implementation: passed
checkpoint_at: 2026-12-29T21:54:56Z
worktree_dirty: false
base_branch: release/0.4.0
base_commit: a28b43fe0266f00ff1cb5c67fe23bbb0a422cee6
gate_deploy: not-started
gate_review: re-review-pending
gate_tests: passing
session_id: 2e1d4639-5e95-4485-a69d-e670bc2e980a
handoff: clean
project: FFinder
progress_schema_version: 1
status: active
path: C:/Users/user/orca/workspaces/FFinder/hearturchin
agent_last_used: Claude Code
provider_last_used: anthropic
model_last_used: claude-sonnet-5-6
effort_last_used: unknown
updated: 2026-12-30
last_milestone: 0.8.0 milestone D complete (pending re-review & push)
deployed: true
deployment_url: https://github.com/AndriiLavrekha/FFinder/releases/tag/v0.7.0
sensitivity: normal
commit_progress: true
---

# FFinder

## Resume Snapshot

0.8.0 Phase 0 (Milestone A gaps), Milestone B (B1–B4), Milestone C (C1–C4), and Milestone D (D1–D4: built-in isolated image/PDF conversions, opt-in external provider contract + unshipped adversarial fixture, optional compact quick launcher via `FFLNC\0\x01`, bounded local `=` calculator, trusted Start menu / closed `ms-settings:` destinations, Reveal-by-default `MZ` classifier, and 3×2,000-input bounded fuzz batches) are implemented in source. Phase 0 (`31ac074`), Milestone B (`ff7125a`), and Milestone C (`d3bc055`) are independently reviewed (0 Critical/High/Medium) and pushed to `public/main`. Milestone D fixes for independent review (`561c2325-ba9b-487d-abdd-d41ea047e914`: 0 Critical, 1 High, 11 Medium, 9 Low) passed `scripts/verify-rust.ps1` (**869 passed; 0 failed; 15 ignored across 89 suites**), `scripts/test-release-packaging.ps1`, and `git diff --check d3bc055` and are awaiting re-review before fast-forward push to `public/main`. Real external providers (`FFmpeg`, `ImageMagick`/`HEIC`, `WinMerge`, `7-Zip`) remain disabled and hidden. Dependency ledger since 0.7.0: `crc32fast = "1.5.0"` and minimal-feature `image = "0.25.9"` (added in C); zero new crates in D. No GitHub Actions, origin push, version bump, tag, signing, publish, or release.

## Current State

Release 0.7.0 is public. New since 0.5.1:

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

Fixed copy staging and cycle and recovery failures, then had the code reviewed twice by a second agent. Fixed its recovery, rename dialog, path and guard findings. `verify-rust.ps1` passed with 801 tests, 15 ignored; packaging passed. Then added the Recycle Bin identity recheck (802 tests).

## Next Action

Try the file tools by hand in a disposable account, run the tray tests, and decide on the plan items listed as missing in the milestone checkpoint. Version bump, release notes, signing and publishing need separate approval.

## Remaining Work

System drives have unreadable folders and journals can expire before a restart. Confirm real sign-in, upgrade, sleep and resume, overnight endurance, two-account privacy, peak startup memory and physical GUI behavior. The rare column drag stall was not reproduced. Delayed background saves now remove disk writes from the drag path.

## Done

Phase 21 automatic file list and local qualification.

## Blockers

No blocker for source. Not release ready: physical GUI and second-account checks are outstanding.

## Deployment

Published v0.7.0 as the latest release on 26 December 2026.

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
