---
project: FFinder
updated: 2026-07-01
---

# Tasks

- [x] Initialize Awesome Progress Tracker files for this repository.
- [x] Create the implementation phase document set under `docs/implementation-phases/`.
- [x] Update cross-references in `docs/README.md` and `docs/05_implementation_roadmap.md`.
- [x] Run required documentation verification commands.
- [x] Record final status in project progress and Obsidian notes.
- [x] Run baseline checks before initial GitHub backup.
- [x] Create initial backup commit.
- [x] Push `main` to `https://github.com/AndriiLavrekha/FFinder`.
- [x] Verify the remote branch exists after push.
- [x] Start the next implementation pass on branch `phase00-01-foundation-usn-scaffold`.
- [x] Execute and record Phase 00 foundation/governance checks.
- [x] Document a project-owned Rust verification path for local PATH ambiguity.
- [x] Add safe Phase 01 NTFS USN scaffold with tests.
- [x] Run and record final verification.
- [x] Commit and push branch `phase00-01-foundation-usn-scaffold`.
- [x] Research official Microsoft API sources for the Phase 01 Windows boundary.
- [x] Document the exact Phase 01 Windows API sequence before adding Windows API calls.
- [x] Add unsafe-boundary ADR before introducing unsafe Rust.
- [x] Add safe USN_RECORD_V3 support to the MVP parser scaffold.
- [x] Verify USN_RECORD_V3 parser support with focused red/green tests.
- [x] Update docs and progress notes for the resolved parser-version decision.
- [x] Push USN_RECORD_V3 parser support to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Add Phase 01 drive-letter discovery APIs in `crates/winfs-usn`.
- [x] Add Phase 01 drive classification and NTFS filesystem detection APIs in `crates/winfs-usn`.
- [x] Keep `CreateFileW`, `DeviceIoControl`, and USN journal query/enumeration out of this slice.
- [x] Verify the discovery/filesystem slice with focused red/green tests, `rtk git diff --check`, and `scripts/verify-rust.ps1`.
- [x] Push discovery/filesystem boundary to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Add read-only volume handle and USN journal query boundary.
- [x] Push read-only journal-query boundary to `origin/phase00-01-foundation-usn-scaffold`.
- [x] Add `FSCTL_ENUM_USN_DATA` record enumeration boundary.
- [x] Add pure tests for walking synthetic enumeration response buffers.
- [x] Verify focused enumeration tests fail before implementation.
- [x] Implement owned enumeration options, batch output, and error mapping.
- [x] Add ignored/manual Windows smoke test for a bounded enumeration batch.
- [x] Run focused green `ffinder-winfs-usn` tests.
- [x] Add pure tests for volume handle path conversion, journal metadata ownership, and journal Win32 error mapping.
- [x] Add ignored/manual Windows smoke test for querying a likely NTFS candidate.
- [x] Run focused red and green `ffinder-winfs-usn` tests.
- [x] Confirm no `FSCTL_ENUM_USN_DATA` implementation exists under `crates/winfs-usn`.
- [x] Run final repository Rust verification and commit without pushing.
