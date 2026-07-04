# Phase 06: CLI and Automation

Status: implemented Phase 06 CLI contract with service-install hardening deferred

## Purpose

Make FFinder usable from scripts, terminals, diagnostics, and automated tests.

## Primary Goal

Turn the CLI into a scriptable automation surface with search, status, volumes, rebuild, structured output, exit codes, and clear daemon-not-running behavior.

## Non-Goals

- Replacing the GUI.
- Providing remote HTTP APIs.
- Adding shell integration.
- Implementing content search.

## Inputs and Dependencies

- Phase 03 query behavior.
- Phase 04 IPC contracts.
- Phase 05 freshness and rebuild status contracts.
- [`../08_backlog_epics_tasks.md`](../08_backlog_epics_tasks.md) Epic 9.

## Deliverables

- [x] `search` command with paging, timeout cancellation, and Ctrl+C cancellation.
- [x] `status` command.
- [x] `volumes` command.
- [x] `rebuild` command with explicit confirmation or force flag.
- [x] Output modes: human, JSON, CSV, and path-only.
- [x] Stable exit codes.
- [x] Daemon-not-running behavior with actionable message.
- [x] CLI integration tests against fake and real service modes.

## Implementation Tasks

- Define command names, arguments, flags, output modes, and exit codes.
- [x] Implement IPC client initialization and version negotiation.
- Implement `status` using structured service health fields.
- Implement `volumes` using indexed volume state and freshness fields.
- Implement `search` with query text, limit, page size, output mode, and timeout.
- [x] Implement cancellation on Ctrl+C or timeout.
- Implement `rebuild` with scoped volume or folder target.
- Convert IPC errors into stable CLI messages and machine-readable JSON errors.
- Add CSV escaping and path-only output tests.
- Add daemon-not-running behavior that does not panic and exits with the documented code.

## Security and Clean-Room Requirements

- Do not print full result sets in diagnostic logs by default.
- Require explicit user action for destructive or expensive rebuild operations.
- Keep CLI copy and examples original.
- Avoid compatibility claims with other tools' command-line syntax.
- Preserve service-side authorization decisions instead of bypassing them in the CLI.

## Testing and Verification

- Argument parsing tests.
- Output golden tests for human, JSON, CSV, and path-only modes.
- IPC fake-service tests for status, volumes, search, rebuild, errors, and cancellation.
- Daemon-not-running integration test.
- Exit code tests for success, no results, invalid query, service unavailable, permission denied, and internal error.
- Run `cargo fmt --all`.
- Run `cargo clippy --workspace --all-targets`.
- Run `cargo test --workspace`.

## Performance or Reliability Gates

- Large result sets must stream or page without storing every row in CLI memory.
- JSON and CSV outputs must remain stable enough for scripts.
- CLI timeout and cancellation must release IPC resources.
- Error messages must be actionable without exposing unnecessary local metadata.

## Documentation Updates

- [x] Add CLI reference with commands, flags, outputs, and exit codes.
- [x] Add examples that use synthetic or original paths.
- [x] Update troubleshooting docs for service unavailable and rebuild-required states.

Current reference: [`../18_cli_reference.md`](../18_cli_reference.md).

## Acceptance Criteria

- Scripts can call `status`, `volumes`, `search`, and `rebuild` reliably.
- JSON output is valid and documented.
- CSV output escapes delimiters, quotes, and newlines correctly.
- Path-only output returns one path per line.
- The CLI reports daemon-not-running clearly with a stable exit code.

## Exit Criteria

- Phase 07 can reuse CLI-tested IPC contracts for GUI fake-service tests.
- Phase 09 can include CLI behavior in install and smoke-test checks.

## Risks and Mitigations

- Risk: output formats change unexpectedly. Mitigation: golden tests and versioned machine-readable fields.
- Risk: CLI bypasses service security. Mitigation: use IPC only and keep privileged operations in the service.
- Risk: rebuild commands cause surprise work. Mitigation: explicit target and confirmation rules.

## Handoff to Next Phase

Phase 07 receives stable client-facing behavior, error categories, and fake-service fixtures for GUI development.
