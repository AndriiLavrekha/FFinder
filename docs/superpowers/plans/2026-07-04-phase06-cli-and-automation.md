# Phase 06 CLI and Automation Execution Prompt

Use this prompt to continue Phase 06 from `docs/implementation-phases/06-cli-and-automation.md`.

## Prompt

You are implementing Phase 06 for FFinder in `D:/Projects/FFinder`. Treat `docs/implementation-phases/06-cli-and-automation.md` as the source of truth. Use TDD: write a focused failing test, verify the failure, implement the smallest production change, then rerun the focused test before moving to the next behavior. Use `rtk` for shell commands and run the project verification script before claiming completion.

Implement the CLI as a scriptable automation surface over the existing Phase 04/05 IPC contracts. Preserve the existing `scan` proof-of-concept command. Add `status`, `volumes`, `search`, and `rebuild` commands with stable output and stable exit codes. Keep privileged and authorization-sensitive behavior service-side; the CLI must use IPC/fake-IPC boundaries rather than bypassing service policy.

Required behavior:

- Parse command names, arguments, flags, output modes, paging, timeout/cancellation identifiers, and rebuild confirmation.
- Support output modes `human`, `json`, `csv`, and `paths` where applicable.
- Render valid JSON with stable field names.
- Escape CSV values containing delimiters, quotes, carriage returns, or newlines.
- Render path-only search output as one path per line.
- Map success, no results, usage errors, invalid query, service unavailable, permission denied, and internal errors to documented exit codes.
- Report daemon-not-running/service-unavailable failures without panicking and with an actionable message.
- Add fake-service tests for status, volumes, search, rebuild, IPC errors, cancellation, and exit-code mapping.
- Add real named-pipe transport coverage where the current dev server can support it without requiring elevation.
- Add CLI reference documentation covering commands, flags, outputs, examples, and exit codes.

Recommended slices:

1. Add IPC result rows carrying paths and protect them with protocol roundtrip tests.
2. Add a CLI service abstraction and fake-service tests before real transport wiring.
3. Implement status and volumes output modes.
4. Implement search output modes, paging, no-results behavior, and invalid-query mapping.
5. Implement rebuild request/response contract and CLI confirmation rules.
6. Implement real named-pipe client initialization and service-unavailable mapping.
7. Document the CLI reference and troubleshooting notes.
8. Run focused tests, `cargo fmt --all -- --check`, `rtk git diff --check`, and `rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1`.

Verification commands:

```powershell
rtk powershell -NoProfile -ExecutionPolicy Bypass -Command '$env:RUSTC=(rustup which rustc); $env:RUSTDOC=(rustup which rustdoc); rustup run stable cargo test --target-dir target/stable-msvc -p ffinder-cli'
rtk powershell -NoProfile -ExecutionPolicy Bypass -Command '$env:RUSTC=(rustup which rustc); $env:RUSTDOC=(rustup which rustdoc); rustup run stable cargo test --target-dir target/stable-msvc -p ffinder-ipc'
rtk cargo fmt --all -- --check
rtk git diff --check
rtk powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\verify-rust.ps1
```

Do not mark Phase 06 complete until the acceptance criteria in `docs/implementation-phases/06-cli-and-automation.md` are satisfied or a blocker is recorded with exact failing evidence.
