---
gate_implementation: in-progress
checkpoint_at: 2026-12-23T12:52:57Z
worktree_dirty: true
base_branch: release/0.4.0
base_commit: beb360aae0abc3b7576a6017003e4fb27708a89d
gate_deploy: blocked
gate_review: in-progress
gate_tests: done
session_id: 779736fa-9454-45b7-b41b-0b12430df1a6
handoff: clean
project: FFinder
progress_schema_version: 1
status: active
path: C:/Users/user/orca/workspaces/FFinder/hearturchin
agent_last_used: Claude Code
provider_last_used: claude
model_last_used: claude-opus-5-6
effort_last_used: unknown
updated: 2026-12-23
last_milestone: Smooth window and update notifications
deployed: false
deployment_url:
sensitivity: normal
commit_progress: true
---

# FFinder

## Resume Snapshot

The repository is public with rewritten history. The earlier repository is a private archive. FFinder can install signed updates. See [ADR 0007](../docs/adr/0007-update-notice-and-release-signing.md) and [publishing an update](../docs/15_release_distribution.md). The window draws with Direct3D 12, see [ADR 0008](../docs/adr/0008-direct3d-window-drawing.md).

Committed on `release/0.4.0`, not pushed or released: folder changes update the index without a full scan. The same work fixes endless full scans of a system drive, which release 0.4.2 has. Results also show the modification and creation time (IPC version 6). See [the design, section 9](../docs/superpowers/specs/2026-12-23-incremental-watcher-design.md).

## Current State

Release 0.4.2 is public and signed. It makes resizing smooth, announces updates with a Windows notification and keeps the window hidden when FFinder starts in the tray.

## Last Session

Folder create, rename and delete now update on their own. A run on real drives showed full scans of the system drive one after another, caused by files that Windows denies access to, short names and a full index budget. All three are fixed. In a four-minute run on real drives, 529 of 530 small updates were applied and the repeated scans stopped. All 598 tests and the packaging check passed.

## Next Action

Push `HEAD:main` to `public` and publish release 0.4.3 once the user agrees. The user signs it. Never push branches of the private archive to the public repository.

## Remaining Work

The aggregate 768 MiB index budget is too small for three large drives with 11.6 million entries, so coverage is partial. Replace the scheduled full scan with the change journal: tests showed that it can be read without administrator rights, without names, and that folder paths can be found by file ID. A rare 2.4 second stall while dragging a column has no known cause. Also open: million-real-file evidence, prolonged endurance, human security review, two-account privacy, physical GUI checks and trusted signing.

## Done

Phase 21 automatic file list and local qualification.

## Blockers

Human security review and a Windows code signing certificate remain pending.

## Deployment

Published as GitHub release v0.4.2.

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
