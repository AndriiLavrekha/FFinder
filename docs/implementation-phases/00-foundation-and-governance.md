# Phase 00: Foundation and Governance

Status: planned execution reference

## Purpose

Confirm that the repository is ready for implementation without creating legal, security, or maintenance debt.

## Primary Goal

Establish the authoritative governance baseline for licensing, clean-room behavior, unsafe Rust, CI, ADRs, release posture, and project progress tracking.

## Non-Goals

- Implementing Windows filesystem access.
- Implementing search, service, CLI, or GUI features.
- Publishing release binaries.

## Inputs and Dependencies

- [`../README.md`](../README.md)
- [`../12_phase_0_review.md`](../12_phase_0_review.md)
- [`../13_decision_log.md`](../13_decision_log.md)
- [`../14_open_questions.md`](../14_open_questions.md)
- [`../16_unsafe_code_policy.md`](../16_unsafe_code_policy.md)
- [`../17_clean_room_policy.md`](../17_clean_room_policy.md)
- Root `README.md`, `CONTRIBUTING.md`, `SECURITY.md`, license files, and CI workflow.

## Deliverables

- Confirmed repository shell and Rust workspace.
- Confirmed dual MIT/Apache-2.0 licensing and `NOTICE`.
- Confirmed clean-room and unsafe-code policies.
- Confirmed ADR template and decision-log workflow.
- Confirmed CI baseline for format, clippy, and tests.
- Project progress tracking initialized for implementation work.

## Implementation Tasks

- Verify root documentation describes FFinder as independent and unaffiliated.
- Verify contribution rules require clean-room disclosure.
- Verify `docs/adr/0000-template.md` exists for future decisions.
- Verify `docs/13_decision_log.md` captures accepted MVP defaults.
- Verify `docs/14_open_questions.md` identifies decisions needed before later phases.
- Verify `docs/16_unsafe_code_policy.md` names the Windows filesystem boundary as the first expected unsafe boundary.
- Verify CI runs on Windows and includes formatting, clippy, and tests.
- Record active implementation work in `project-progress/`.

## Security and Clean-Room Requirements

- Do not copy proprietary documentation wording, query examples, UI assets, icons, database formats, or private protocol behavior.
- Keep FFinder naming and user-facing text independent.
- Require an ADR before introducing new unsafe Rust.
- Reject dependencies that create unapproved licensing constraints.
- Keep MVP security claims limited to accepted local system-wide metadata mode.

## Testing and Verification

- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.
- Review the policy documents for internal consistency.
- Confirm CI uses the same baseline commands or a documented equivalent.

## Performance or Reliability Gates

- Empty or minimal workspace builds must be repeatable on Windows.
- CI failures must block implementation phases until resolved.
- Governance docs must state clear recovery paths for policy violations.

## Documentation Updates

- Update the decision log when a governance default changes.
- Update open questions when a blocked decision is resolved.
- Update contribution and security docs when new contribution or reporting workflows are added.

## Acceptance Criteria

- Repository ownership, license, clean-room rules, unsafe-code rules, ADR process, and CI expectations are documented.
- Project progress tracking exists and identifies the next implementation phase.
- No implementation phase is blocked by missing baseline documentation.

## Exit Criteria

- Phase 01 can begin with clear rules for Windows API research, unsafe boundaries, and clean-room constraints.
- The project can distinguish proof-of-concept code from production architecture.

## Risks and Mitigations

- Risk: early implementation bypasses policy. Mitigation: require ADRs and phase gates before unsafe or security-impacting work lands.
- Risk: clean-room drift. Mitigation: keep source-derived facts separate from engineering inferences and reject copied examples.
- Risk: CI is treated as optional. Mitigation: every phase lists verification commands explicitly.

## Handoff to Next Phase

Phase 01 receives the accepted decision that an elevated CLI proof of concept is allowed only for Windows API discovery and must not become the production privilege model.
