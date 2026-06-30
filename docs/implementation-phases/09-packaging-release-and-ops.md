# Phase 09: Packaging, Release, and Ops

Status: planned execution reference

## Purpose

Prepare a credible public alpha that users can install, run, diagnose, update, and remove.

## Primary Goal

Produce GitHub Releases artifacts, portable ZIP, MSI installer, checksums, release notes, install/uninstall tests, signing path, and troubleshooting documentation.

## Non-Goals

- Broad marketing launch.
- Enterprise deployment guarantees.
- Remote administration.
- V1 power features beyond the MVP release boundary.

## Inputs and Dependencies

- Phase 06 CLI.
- Phase 07 GUI.
- Phase 08 folder fallback if included in alpha scope.
- [`../15_release_distribution.md`](../15_release_distribution.md)
- Root `LICENSE`, `LICENSE-MIT`, `LICENSE-APACHE`, `NOTICE`, `SECURITY.md`, and `CONTRIBUTING.md`.

## Deliverables

- GitHub Releases workflow.
- Portable ZIP package.
- MSI installer.
- SHA-256 checksums.
- Release notes template.
- Install, upgrade, uninstall, and portable-run checks.
- Signing plan and unsigned-build labeling rules.
- User guide, admin guide, security model doc, troubleshooting guide, and known limitations.
- Issue templates and support diagnostics guidance.

## Implementation Tasks

- Define artifact names and versioning scheme.
- Build release workflow for Windows artifacts.
- Package CLI, GUI, service binary, docs, license files, and `NOTICE`.
- Create MSI installer that registers and removes the service cleanly.
- Create portable ZIP mode with documented limitations.
- Generate SHA-256 checksums for artifacts.
- Add release notes template with known limitations and verification checklist.
- Add install, upgrade, uninstall, and portable smoke tests.
- Add troubleshooting docs for service, permissions, indexing, stale roots, and rebuild states.
- Define signing path and label unsigned builds clearly when signing is unavailable.

## Security and Clean-Room Requirements

- Include license and notice files in every artifact.
- Do not ship copied icons, assets, screenshots, or docs.
- Document local metadata visibility and MVP security limitations.
- Avoid collecting telemetry unless a future decision explicitly approves it.
- Ensure uninstall removes service registration and documents retained user data.

## Testing and Verification

- Clean machine install test.
- Upgrade test.
- Uninstall test.
- Portable run test.
- Service permission test.
- Artifact checksum verification test.
- Release package content test for licenses, notice, security model, and known limitations.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.
- Run release workflow dry run or local package build where practical.

## Performance or Reliability Gates

- Installed service must start after reboot or document manual start behavior.
- Uninstall must leave the system in a known state.
- Portable mode must not require hidden service registration unless documented.
- Release diagnostics must help distinguish service, IPC, index, and permission failures.

## Documentation Updates

- Add or update README installation section.
- Add user guide, admin guide, troubleshooting guide, and security model docs.
- Add release checklist and known limitations.
- Update contribution docs with release validation expectations.

## Acceptance Criteria

- A user can download an artifact, verify checksum, install or run portable mode, search, inspect status, and uninstall.
- Release artifacts include required license and notice files.
- Known limitations and security model are explicit.
- Manual release review can happen before publishing.

## Exit Criteria

- Public alpha release process is repeatable.
- Phase 10 can use alpha feedback, benchmark data, and issue reports to prioritize V1 hardening.

## Risks and Mitigations

- Risk: unsigned builds reduce trust. Mitigation: signing plan, clear labels, checksums, and limited alpha wording.
- Risk: installer leaves service artifacts behind. Mitigation: install/uninstall tests and documented data retention.
- Risk: release docs overpromise. Mitigation: known limitations and security model review before release.

## Handoff to Next Phase

Phase 10 receives packaged MVP feedback, diagnostics, performance data, and support issues to guide V1 hardening and power features.
