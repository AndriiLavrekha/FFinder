# Read-Only API Facade & Stdio MCP Server Design

**Date:** 2026-12-30  
**Status:** Approved (Option A) — [ADR 0018](../../adr/0018-read-only-api-and-mcp-server.md)

## Goals

1. Expose FFinder's existing per-user IPC 9 metadata index and isolated read-only local tools to AI clients via a synchronous JSON-RPC 2.0 `stdio` MCP server (`ffinder mcp`).
2. Extract a shared `#![forbid(unsafe_code)]` Rust facade (`crates/ffinder-api`) holding policy, request/response models, scoping, exclusions, and bounded plain-text/extracted-text scanning so MCP and future programmatic consumers share one security boundary.
3. Preserve IPC protocol 9, the 0.7.0 `profile.ffprofile` format, existing `ffinder ... --output json` CLI output, and zero new `unsafe` code.

## Non-Goals

- No mutating tools (rename, move, copy, recycle, extract, convert, launch, rebuild, shutdown, tag writes).
- No HTTP listener, TCP port, remote exposure, or `tokio` async runtime.
- No auto-spawning of the FFinder background service.
- No background content indexing or persistence of MCP queries/snippets/history.

## Architecture

```text
MCP client (Claude Desktop / Cursor / VS Code / Antigravity)
    │ newline-delimited JSON-RPC 2.0 over stdin/stdout (<= 256 KiB/line)
    ▼
crates/ffinder-mcp  (#![forbid(unsafe_code)])
    │ typed calls, JSON schemas, annotations, error mapping
    ▼
crates/ffinder-api  (#![forbid(unsafe_code)])
    │ ApiPolicy, --root containment, preferred:[], exclusions, caps
    ├── IndexClient    ──► NamedPipeIndexClient (IPC 9 read-only, crates/ffinder-app/src/mcp.rs)
    └── LocalToolHost  ──► WindowsLocalToolHost (checked::item, B3 extract-worker,
                           C3 inspect_archive_file, TrustedStore::tags(None))
```

## CLI Invocation

```text
ffinder mcp [--root <dir>]... [--allow-content] [--allow-archives] [--allow-tags] [--pipe <segment>]
```

- All diagnostics and `--help` output go to `stderr` so `stdout` carries strictly JSON-RPC messages.
- Every `--root <dir>` is verified at startup (local NTFS, non-reparse, non-UNC, outside `%LOCALAPPDATA%\FFinder` and `%LOCALAPPDATA%\Programs\FFinder`). Invalid flags or roots exit with code `2`.
- Clean `stdin` EOF exits with code `0`.

## MCP Protocol Lifecycle

- Supported protocol versions: `2025-06-18`, `2025-03-26`, `2024-11-05`. On `initialize`, echoes the client's version when supported, otherwise returns `2025-06-18`.
- Incoming line cap: `MAX_MCP_LINE_BYTES = 262_144` (256 KiB). Oversized lines are drained to `\n` without unbounded buffering and return JSON-RPC error `-32600` (`Invalid Request`).
- JSON-RPC methods:
  - `initialize` → server info (`name: "ffinder"`, `version`), `capabilities: { tools: {} }`, negotiated `protocolVersion`.
  - `notifications/initialized`, `notifications/cancelled` → no reply (notifications never emit output).
  - `ping` → `{}`.
  - `tools/list` → ONLY tools permitted by `ApiPolicy`, with `annotations: { readOnlyHint: true, destructiveHint: false, idempotentHint: true, openWorldHint: false }` and strict `additionalProperties: false` input schemas.
  - `tools/call` → validates tool name and typed arguments (`-32602` on unknown tool or malformed/extra params); calls `ReadOnlyApi`. Policy/runtime errors return `{ content: [{ type: "text", text }], isError: true }`; successes return `{ content: [{ type: "text", text }], structuredContent, isError: false }`.

## Tools & Bounds

| Tool | Gate | Input Fields | Hard Bounds / Notes |
|---|---|---|---|
| `index_status` | Default | `{}` | Omits `client_sid`; returns `health`, `generation`, `volumes`, filtered `folder_roots`, `scoped_roots`. |
| `list_roots` | Default | `{}` | Returns configured folder roots & volumes filtered to overlap `--root`. |
| `search_files` | Default | `query` (required), `limit?`, `offset?`, `sort?`, `descending?` | `limit` default 50, max 100 default / 500 ceiling. Sends `preferred: []`. Rejects `content:`; rejects `tag:` unless `--allow-tags`. Post-IPC scope + private-data filter scans up to 10×200 = 2,000 raw rows when scoped. |
| `search_content` | `--allow-content` | `needle` (required, 1..=256 B), `case_sensitive?`, `paths?`, `query?`, `max_files?`, `max_hits?` | Default `max_files: 200` (ceiling 500), `max_hits: 100` (ceiling 250), `4 MiB`/plain file, `8 MiB`/doc (via Low-IL `extract-worker`), `64 MiB` total/call, `256 KiB` line cap, `240`-char BiDi-escaped snippets. Enforces covering index exclusions when service is reachable. |
| `inspect_archive` | `--allow-archives` | `path` (required), `name_filter?`, `offset?`, `limit?` | Single-disk `.zip`/`.jar` only via Low-IL streaming worker (`< 4 GiB`), zero extraction, `limit` default 200 / max 500 (ceiling 4,096), BiDi-escaped names, distinct `ordinal`. |
| `list_tags` | `--allow-tags` | `{}` | Read-only tag metadata from `FFTAG\0\x01` (tag ID, name, color, scoped binding count). |
| `search_by_tag` | `--allow-tags` | `tag` (required), `limit?`, `offset?` | Case-insensitive tag name match; returns only bound paths inside `--root` and outside private FFinder data. |

*(Note: `list_tags` and `search_by_tag` are both gated behind `--allow-tags`, so default mode exposes 3 tools, `--allow-content` adds 1, `--allow-archives` adds 1, and `--allow-tags` adds 2 — 7 total when all opt-ins are enabled.)*

## Scoping Semantics

- `normalize_local_root`: local ASCII drive path `X:\...`, backslash-only, no `..`/`.` segments, no NUL/control chars, no ADS colons (`[2..].contains(':')`), trailing `\` trimmed except drive roots `X:\`.
- `path_within_root`: uppercase case-fold; `path == root` or `path` starts with `{root}\` (or `{root}` when root ends with `\`). Ensures `C:\Proj` never matches `C:\Projects`.
- Private FFinder directories (`%LOCALAPPDATA%\FFinder`, `%LOCALAPPDATA%\Programs\FFinder`) are always excluded, even with no `--root` configured (fail-closed if `data_local_dir()` is unavailable).
- Folder-root overlap for `list_roots`/`index_status`: returns a root when it is within an allowed root OR an allowed root lies inside it.

## Error Mapping

- `ApiErrorCode::{InvalidArgument, PermissionDenied, NotFound, ServiceUnavailable, LimitExceeded, Internal}` carry static or sanitized messages without leaking internal SIDs, stack traces, or out-of-root paths.
- JSON-RPC errors: `-32700` parse error, `-32600` invalid request / oversized line, `-32601` method not found, `-32602` invalid params / unknown tool / extra properties.

## Verification Strategy

1. Unit tests in `crates/ffinder-api`: boundary checks & `OR`-injection resistance, opt-in gates, `preferred: []`, `content:`/`tag:` rejection, exclusions & caps & BiDi escaping, archive & tag scoping.
2. Unit tests in `crates/ffinder-mcp`: `initialize`/`ping`/EOF lifecycle, hidden opt-in tools & direct call rejection, malformed JSON / unknown method / extra fields / oversized line (> 256 KiB), tool call round-trips.
3. `crates/ffinder-app/tests/role_dispatch.rs`: `mcp` role dispatch preserving flags.
4. `crates/ffinder-app/tests/mcp_stdio.rs`: real `ffinder.exe mcp` child process validating bad `--root` rejection (missing, junction, `%LOCALAPPDATA%\FFinder`), `initialize` / `tools/list` / `tools/call`, Low-IL PDF extraction & plain-text `search_content`, Low-IL `.zip` `inspect_archive`, out-of-root rejection, hidden disabled tags tool, and clean EOF exit `0`.
5. Workspace gates: `scripts/verify-rust.ps1`, `scripts/test-release-packaging.ps1`, `git diff --check 2deee1a..HEAD`, independent read-only security review until 0 Critical/High/Medium remain.
