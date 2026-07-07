# ADR 0004: Shell Integration Security Boundary

Status: proposed

## Context

Future Windows shell integration could add context menu actions such as "Search with FFinder" or "Index this folder". Those actions run in a sensitive UI path: selected filesystem paths may contain secrets, command invocation is easy to quote incorrectly, and shell extensions can degrade Explorer stability.

FFinder currently has no shell extension or shell action runtime.

## Decision

Before any shell integration code is implemented, the project must accept a dedicated design that keeps shell actions out-of-process and routes mutating behavior through the existing service authorization boundary.

The future design must satisfy:

- No in-process Explorer shell extension for the first implementation unless a separate native-extension review accepts the stability and signing risk.
- Prefer a simple external command registration that launches an FFinder binary with quoted, literal path arguments.
- Treat selected paths as untrusted input and never concatenate them into shell command strings.
- Require explicit user-visible confirmation before adding or rebuilding folder roots from shell actions.
- Route all index mutations through service IPC and service-side authorization.
- Do not enable remote/network behavior from shell actions.
- Log only high-level action outcomes by default, not full selected path lists.
- Provide uninstall/disable instructions before public release.

## Consequences

- Shell integration remains disabled until this ADR is reviewed and accepted.
- Any implementation must start with tests for path quoting, argument parsing, explicit confirmation state, and service authorization behavior.
- MSI/installer registry work must not silently enable shell actions.
- GUI/CLI may expose local commands later, but those commands must not bypass the service.
