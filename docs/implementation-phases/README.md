# Implementation Phases

Status: active execution guide

This directory expands the high-level roadmap into phase-by-phase execution references. Each phase file defines goals, concrete tasks, gates, security requirements, verification requirements, acceptance criteria, exit criteria, risks, and handoff expectations.

The high-level strategy remains in [`../05_implementation_roadmap.md`](../05_implementation_roadmap.md). The backlog remains in [`../08_backlog_epics_tasks.md`](../08_backlog_epics_tasks.md). When implementation begins, use these phase files as the working references.

## Phase Ordering

| Phase | File | Summary |
|---|---|---|
| 00 | [`00-foundation-and-governance.md`](00-foundation-and-governance.md) | Confirm project governance, clean-room rules, unsafe-code policy, CI, ADR process, and tracking. |
| 01 | [`01-ntfs-enumeration-poc.md`](01-ntfs-enumeration-poc.md) | Build a disposable elevated CLI proof of concept for NTFS enumeration through documented Windows APIs. |
| 02 | [`02-core-model-and-persistence.md`](02-core-model-and-persistence.md) | Implement the core identity model, snapshot persistence, WAL/checkpoint rules, tombstones, and dirty-volume state. |
| 03 | [`03-query-language-and-search-engine.md`](03-query-language-and-search-engine.md) | Implement the reduced MVP query grammar, parser diagnostics, candidate generation, indexes, paging, and cancellation. |
| 04 | [`04-service-and-ipc-foundation.md`](04-service-and-ipc-foundation.md) | Introduce the minimal Windows service and named-pipe IPC foundation. |
| 05 | [`05-journal-replay-and-live-updates.md`](05-journal-replay-and-live-updates.md) | Harden USN replay, live updates, restart catch-up, rename/move/delete handling, and crash-order behavior. |
| 06 | [`06-cli-and-automation.md`](06-cli-and-automation.md) | Turn the CLI into a scriptable automation surface. |
| 07 | [`07-gui-mvp.md`](07-gui-mvp.md) | Build the `egui`/`eframe` GUI MVP against IPC contracts. |
| 08 | [`08-folder-indexing-fallback.md`](08-folder-indexing-fallback.md) | Add non-NTFS folder indexing fallback with honest freshness reporting. |
| 09 | [`09-packaging-release-and-ops.md`](09-packaging-release-and-ops.md) | Prepare public alpha packaging, release artifacts, installer behavior, and operational docs. |
| 10 | [`10-v1-hardening-and-power-features.md`](10-v1-hardening-and-power-features.md) | Harden V1 and add power-user features after the MVP is credible. |
| 11 | [`11-v2-advanced-and-enterprise.md`](11-v2-advanced-and-enterprise.md) | Explore V2 advanced and enterprise capabilities. |

## Dependency Map

- Phase 00 gates all implementation work.
- Phase 01 proves documented Windows filesystem access before production service work depends on it.
- Phase 01 Windows API work must follow [`01-windows-api-sequence.md`](01-windows-api-sequence.md) and [`../adr/0001-windows-filesystem-api-boundary.md`](../adr/0001-windows-filesystem-api-boundary.md).
- Phase 02 provides the stable model and persistence rules used by Phases 03, 05, 06, and 07.
- Phase 03 provides query semantics and search APIs needed by CLI and GUI clients.
- Phase 04 establishes the service and IPC boundary required by Phases 05, 06, and 07.
- Phase 05 makes the index fresh enough for daily use.
- Phase 06 and Phase 07 can proceed in parallel after the service and query contracts stabilize.
- Phase 08 depends on core model, persistence, search, CLI, and GUI settings surfaces.
- Phase 09 depends on the MVP user path: install, index, search, diagnose, uninstall.
- Phase 10 starts after public alpha feedback and performance data are available.
- Phase 11 starts only after V1 security, reliability, and maintenance costs are understood.

## Required Gates Before Moving Forward

- Every phase must end with passing `cargo fmt --all`, `cargo clippy --workspace --all-targets`, and `cargo test --workspace`, unless the phase file lists a narrower documentation-only verification.
- Local Windows verification can use `../../scripts/verify-rust.ps1` to pin rustup stable tools when PATH contains conflicting Rust or MinGW installations.
- Windows API boundary work must comply with [`../16_unsafe_code_policy.md`](../16_unsafe_code_policy.md).
- All examples, docs, UI copy, protocols, and data formats must comply with [`../17_clean_room_policy.md`](../17_clean_room_policy.md).
- Security-impacting behavior must be captured in the decision log or an ADR before it becomes a release promise.
- Performance claims require benchmark evidence on a named corpus and machine class.
- Moving from a proof of concept to production code requires explicit review of privilege boundaries and failure modes.

## MVP Boundary Reminders

- MVP indexes filename/path metadata first; content and property indexing are V2 work.
- MVP uses explicit local system-wide metadata mode and must warn users about that mode.
- MVP IPC is Windows named pipes; HTTP and remote APIs are deferred.
- Regex is deferred until limits, cancellation, and benchmark gates are in place.
- ACL-aware enterprise behavior is not an MVP claim.
- Compatibility with proprietary formats or private protocols is not a goal.

## Related References

- [`../13_decision_log.md`](../13_decision_log.md)
- [`../16_unsafe_code_policy.md`](../16_unsafe_code_policy.md)
- [`../17_clean_room_policy.md`](../17_clean_room_policy.md)
- [`../06_testing_and_quality_strategy.md`](../06_testing_and_quality_strategy.md)
- [`../15_release_distribution.md`](../15_release_distribution.md)
- [`../14_open_questions.md`](../14_open_questions.md)
