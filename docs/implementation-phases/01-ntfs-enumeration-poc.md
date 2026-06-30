# Phase 01: NTFS Enumeration Proof of Concept

Status: planned execution reference

## Purpose

Prove that FFinder can enumerate NTFS metadata through documented Windows APIs and reconstruct representative paths.

## Primary Goal

Build a disposable elevated CLI proof of concept that performs read-only volume discovery, USN journal query, initial enumeration, record parsing, parent/name table construction, and path reconstruction.

## Non-Goals

- Defining the production privilege model.
- Building the Windows service.
- Persisting the final index format.
- Supporting non-NTFS folder roots.
- Claiming compatibility with proprietary databases or protocols.

## Inputs and Dependencies

- Phase 00 governance baseline.
- [`../04_technical_challenges_and_solutions.md`](../04_technical_challenges_and_solutions.md)
- [`../08_backlog_epics_tasks.md`](../08_backlog_epics_tasks.md) Epic 2.
- [`../16_unsafe_code_policy.md`](../16_unsafe_code_policy.md)
- [`01-windows-api-sequence.md`](01-windows-api-sequence.md)
- [`../adr/0001-windows-filesystem-api-boundary.md`](../adr/0001-windows-filesystem-api-boundary.md)
- Public Microsoft documentation for volume handles, filesystem type queries, USN journal queries, and enumeration APIs.

## Deliverables

- Safe drive-letter discovery and filesystem detection boundary before handle work.
- Volume discovery prototype.
- Volume handle opening and filesystem type detection.
- USN journal query prototype.
- Initial enumeration command, for example `ffinder-cli indexer scan C:`.
- USN record parser for supported record versions.
- Parent/name table and path reconstruction prototype.
- Error mapping for access denied, unsupported filesystem, offline volume, malformed record, and journal unavailable.
- Compliance with the accepted Windows API sequence and unsafe-boundary ADR.

Current state: `crates/winfs-usn` adds safe owned drive-root, drive-type, filesystem metadata, NTFS candidate, read-only volume-handle, and USN journal metadata query APIs. `FSCTL_ENUM_USN_DATA` enumeration remains the next Phase 01 implementation step.

## Implementation Tasks

- Create a narrow Windows filesystem API boundary crate or prototype module.
- Implement volume enumeration using the accepted sequence in [`01-windows-api-sequence.md`](01-windows-api-sequence.md).
- Open volumes read-only and report privilege or access errors clearly.
- Detect filesystem type and continue only for NTFS in this phase.
- Query the USN journal metadata and record journal identifiers.
- Enumerate records without mutating filesystem state.
- Parse USN record versions needed for modern NTFS and reject malformed buffers safely.
- Build a parent/name table from enumerated records.
- Reconstruct sample absolute paths from parent chains.
- Expose a CLI command that prints counts, representative paths, and error summaries.
- Keep the proof-of-concept surface easy to delete or replace.

## Security and Clean-Room Requirements

- Use only documented Windows APIs and public Microsoft documentation.
- Keep unsafe code inside the boundary crate or prototype module.
- Add safety comments for every unsafe block.
- Convert raw Windows buffers into project-owned safe model types before crossing the boundary.
- Do not log full paths by default in test logs unless the test data is created by the test.
- Do not describe the elevated CLI as the production privilege model.

## Testing and Verification

- Unit tests for USN record parsing, malformed record rejection, and error mapping.
- Golden tests for parent/name path reconstruction.
- Integration test on a temporary NTFS location when available.
- Manual elevated scan on a real system volume with read-only behavior confirmed.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- Enumeration must stream records without requiring all raw buffers to stay in memory.
- Parser must reject invalid length, alignment, and version data without panics or undefined behavior.
- The CLI must report partial failure by volume and exit with a documented status.

## Documentation Updates

- Keep the accepted unsafe Windows API boundary ADR current if implementation findings require changes.
- Update the research map with the public Microsoft API pages used.
- Update troubleshooting notes with common privilege and volume errors discovered during the proof of concept.

## Acceptance Criteria

- The proof of concept enumerates a real NTFS volume read-only.
- It reports file and directory counts.
- It reconstructs representative paths from parent references.
- Parser and reconstruction tests cover normal and malformed cases.
- The docs clearly state that this phase is disposable discovery work.

## Exit Criteria

- Reusable safe model types and error categories are ready for Phase 02.
- Known Windows API risks are documented.
- Unsupported filesystem behavior is explicit.

## Risks and Mitigations

- Risk: proof-of-concept code leaks into production unchanged. Mitigation: keep module boundaries explicit and document disposable parts.
- Risk: unsafe parser bugs. Mitigation: strict buffer validation, fuzz or fixture tests, and small unsafe scopes.
- Risk: privilege assumptions become user promises. Mitigation: state that production clients remain unprivileged after service work.

## Handoff to Next Phase

Phase 02 receives validated identity data, path graph requirements, parser behavior, and error categories needed for stable model and persistence design.
