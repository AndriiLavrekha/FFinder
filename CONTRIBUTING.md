# Contributing to FFinder

FFinder is in Phase 0. Contributions should strengthen the architecture baseline, tests, or small Rust foundations without widening MVP scope.

## Ground Rules

- Follow `AGENTS.md` for repository-specific contributor guidance.
- Read `docs/12_phase_0_review.md` and `docs/13_decision_log.md` before implementation work.
- Keep the MVP narrow: Windows, NTFS, filename/path metadata, local machine.
- Do not add content indexing, remote APIs, AI features, public plugin SDKs, or enterprise ACL-aware claims without an accepted decision record.
- Preserve the service/client privilege boundary.

## Clean-Room Requirement

Do not copy proprietary assets, documentation wording, screenshots, installer text, private protocols, database formats, or UI designs from other file-search products. Public documentation can inform feature categories, but implementation, examples, docs, and assets must be original.

See `docs/17_clean_room_policy.md`.

## Code Standards

- Rust edition: 2024.
- Run `.\scripts\verify-rust.ps1` before opening a pull request.
- CI-equivalent checks are `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`.
- Keep unsafe code out of new crates unless an ADR explicitly approves it.
- Put Windows API unsafe boundaries in narrow crates with documented invariants.

## Pull Requests

Pull requests should include:

- summary of changes;
- linked issue or decision record if relevant;
- tests or verification commands run;
- security or clean-room implications;
- screenshots only for GUI changes.

## Decision Records

Use `docs/adr/0000-template.md` for architectural decisions that affect API contracts, persistence, security, release process, dependency choices, or MVP scope.
