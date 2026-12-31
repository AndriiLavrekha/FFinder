# ADR 0018 · Read-only API facade and stdio MCP server

Status: accepted for 0.8.0 (Option A), 2026-12-30.

Related: [ADR 0004](0004-shell-integration-security.md), [ADR 0006](0006-private-pipe-ownership.md), [ADR 0012](0012-file-actions-boundary.md), [ADR 0013](0013-reading-file-contents-on-request.md), [ADR 0014](0014-local-file-tools.md), [ADR 0015](0015-isolated-extraction-and-local-search.md), [ADR 0016](0016-cleanup-similar-photos-and-archives.md), [ADR 0017](0017-external-providers-and-quick-launcher.md).

## Context

AI coding assistants and desktop agents on Windows lack a fast, safe, local file index and repeatedly fall back to slow recursive directory walks. FFinder already provides a per-user, USN-backed in-memory metadata index behind Named Pipe IPC protocol 9 (`crates/ipc`), plus isolated read-only local tools (Low-IL `extract-worker` document extraction, streaming ZIP/JAR inspection, and `FFTAG\0\x01` local tags).

The user approved **Option A**: a shared `#![forbid(unsafe_code)]` read-only Rust API crate (`ffinder-api`) and a synchronous JSON-RPC 2.0 `stdio` MCP server (`ffinder-mcp`) wired into the unified `ffinder.exe` binary as `AppRole::Mcp`, leaving IPC 9, the 0.7.0 `profile.ffprofile` schema, and existing `ffinder ... --output json` CLI commands untouched.

## Decision

### 1. Crate Layout and Zero New Unsafe Code

- **`crates/ffinder-api`** (`#![forbid(unsafe_code)]`): defines `ApiPolicy`, typed `serde` request/response contracts (all request structs reject unknown fields), sanitized `ApiError`, authoritative `--root` scoping, bounded content scanning helpers, and two narrow host traits (`IndexClient` and `LocalToolHost`).
- **`crates/ffinder-mcp`** (`#![forbid(unsafe_code)]`): synchronous newline-delimited JSON-RPC 2.0 `stdio` server supporting MCP protocol versions `2025-06-18`, `2025-03-26`, and `2024-11-05`. Reads incoming lines up to `256 KiB` (draining oversized lines without retaining them in RAM). Writes strictly JSON-RPC responses to `stdout` and diagnostics to `stderr`. Exits cleanly with code `0` on `stdin` EOF.
- **`AppRole::Mcp(Vec<String>)`** in `crates/ffinder-app`: dispatches `ffinder mcp [--root <dir>]... [--allow-content] [--allow-archives] [--allow-tags] [--pipe <segment>]`. Implements `IndexClient` over the existing current-user Named Pipe IPC 9 transport (without auto-spawning the background service) and implements `LocalToolHost` solely by reusing existing A2 (`checked::item`, `checked::pin_directory`, `checked::in_private_data`), B3 (`extract::extract_document_bytes`), C3 (`extract::inspect_archive_file`), and `TrustedStore::tags(None)`. **Zero new `unsafe` blocks are introduced.**

### 2. Strict Read-Only Posture and Opt-In Capabilities

- No mutating operations (`rename`, `move`, `copy`, `recycle`, `extract`, `convert`, `launch_app`, `Rebuild`, `FolderSetup`, `FolderExclusions` writes, or `Shutdown`) exist anywhere in `ffinder-api` or `ffinder-mcp`. Prompt injection from untrusted files or tool outputs cannot mutate disk state or bypass FFinder's human review dialogs.
- Default-enabled tools:
  - `index_status` — service health, generation, volumes, freshness, filtered folder roots, and active `--root` scope (omits `client_sid` and internal pipe details).
  - `list_roots` — configured indexed folder roots and volumes filtered to overlap `--root` when scoped.
  - `search_files` — metadata search over IPC 9 (`limit` default 50, max 100 default / 500 ceiling). Always sends `preferred: []` so opened-file ranking history never leaks to agents. Rejects `content:` clauses and rejects `tag:` clauses unless `--allow-tags` is set. `stale_warning` names every folder in scope whose scan runs or waits. A folder that stays `stale` because Windows protects parts of it does not count.
- Opt-in tools (both **omitted from `tools/list`** and **rejected on direct `tools/call`** unless explicitly enabled via CLI flag):
  - `--allow-content` → `search_content`: bounded literal text search (`1..=256` B needle) over explicit `paths` or a metadata `query` (default max 200 files / 500 ceiling, 4 MiB plain text / 8 MiB document, 64 MiB total/call, 100 hits default / 250 ceiling, 240-char BiDi-escaped snippets). Documents run inside B3's Low-IL `extract-worker` (`5 s`, `128 MiB`).
  - `--allow-archives` → `inspect_archive`: read-only single-disk `.zip`/`.jar` listing via C3's Low-IL streaming worker (`<= 500` rows/call default / 4,096 ceiling, distinct ordinals, BiDi-escaped names, zero extraction).
  - `--allow-tags` → `list_tags` and `search_by_tag`: read-only view of `FFTAG\0\x01` bindings, strictly filtered by `--root` and private-data exclusions.

### 3. Authoritative Path Scoping, Exclusions, and Lifecycle

- Each `--root <dir>` argument is validated at startup through `checked::pin_directory` and `!checked::in_private_data` (local NTFS, non-reparse, non-UNC, no `..`/`.`/ADS/control chars, outside `%LOCALAPPDATA%\FFinder` and `%LOCALAPPDATA%\Programs\FFinder`). Any invalid `--root` fails fast with exit code `2` and empty `stdout`.
- With exactly one `--root`, the service query also gets `within:"<root>"`, because a call looks at only the first 2,000 matches. This only narrows the search. Query rewriting alone is **never** trusted for containment (since path separators can bypass string prefixes). The index answers with `/`, so rows are turned into `\` paths before every check. `ffinder-api` performs authoritative post-IPC Windows case-folded boundary matching (`path == root` or starts with `{root}\`, preventing `C:\Proj` from matching `C:\Projects`) and excludes private FFinder data even when `--root` is empty (fail-closed).
- When `search_content` runs against a reachable service with explicit `paths`, covering folder-root exclusions are fetched read-only via IPC 9 (`FolderRoots` + `FolderExclusions { exclusions: None }`) and matching paths are skipped (`skipped_excluded`). Roots whose exclusions cannot be loaded or parsed (such as custom `FolderRule::Contains` rules) fail closed by skipping candidates under those roots with a warning. If the service is offline during an explicit `paths` scan, root/private-data/A2 handle checks still apply and a warning notes that index exclusions could not be checked. Local file and archive opens also enforce `checked::unique` (`NumberOfLinks == 1`) so pre-existing NTFS hard links cannot bypass `--root`.
- `ffinder mcp` never spawns or shuts down the FFinder background service; if unavailable, IPC-backed tool calls return `isError: true` with an actionable message.

### 4. Dependencies

- Reuses `serde = "1"` (already present in `Cargo.lock` as `1.0.228`, MIT OR Apache-2.0) with `derive`.
- Adds `serde_json = "1"` (MIT OR Apache-2.0, zero unsafe) for typed JSON schemas and JSON-RPC 2.0 serialization.
- No async runtime (`tokio`) and no HTTP server or TCP listener are added; loopback HTTP/REST remains deferred until a concrete non-MCP HTTP consumer exists.

## Consequences

- Agents gain millisecond local file discovery and opt-in bounded content/archive/tag inspection over `stdio` without open ports, bearer-token lifecycle complexity, or mutation risk.
- IPC protocol 9, `profile.ffprofile` (0.7.0), and existing `ffinder ... --output json` CLI commands remain unchanged.
- Future transports (such as a persistent JSON line API or opt-in authenticated loopback HTTP) can sit directly on top of `ffinder-api` without duplicating policy or validation logic.
