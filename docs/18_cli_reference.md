# CLI Reference

Status: Phase 10 implemented contract plus unified-shell role subcommands

The `ffinder` CLI is a scriptable client surface inside the single unified executable. The Phase 01 `scan` command remains a bounded NTFS proof of concept. Service-backed commands use the IPC boundary and are intended for automation, diagnostics, and install smoke tests. Phase 10 profile, file-list, alpha-triage, and V1 regression commands are local utilities and do not contact the service.

## Role Subcommands

With no arguments, `ffinder` opens search and registers the tray icon. `ffinder tray` starts quietly. Both restore an existing tray window. Other arguments select a role or CLI verb.

```powershell
ffinder service [--pipe <segment>] [--folder-root-config <path>] [--request-limit <n>]
ffinder tray
ffinder gui
ffinder admin shutdown [--pipe <segment>]
ffinder admin service uninstall
ffinder admin service stop
ffinder admin startup enable
ffinder admin startup disable
ffinder admin startup status
ffinder admin cache status
ffinder admin cache enable
ffinder admin cache clear
ffinder admin cache disable
```

Use admin shutdown under the account that started the background process. Machine service installation and startup are disabled. The stop and uninstall commands remain available for cleanup of earlier installations and require elevation.

The standard per-user profile enables caching by default. Check `admin cache status` at any time. Use Settings for live changes. For CLI changes, exit the tray and stop the service first. The admin tool locks the default settings file while it changes the preference. Clear removes the saved indexes but preserves the setting. Disable also keeps caching off on future launches. Enable permits the next complete scan to write snapshots.

IPC version 6 adds the modification and creation time. Version 5 added the sort order of a search. Version 4 added cache controls and the storage directory. Version 3 added indexed size, UTC modification date and item kind. The new service replies to older requests in their original format. Stop older processes before upgrading. Large pages may contain fewer rows than requested. Resume at the returned `next_offset` and repeat the query if its generation changes.

## Commands

```powershell
ffinder status [--output human|json|csv]
ffinder volumes [--output human|json|csv]
ffinder folders [--output human|json|csv]
ffinder folders add <id> <path> [--output human|json|csv]
ffinder folders remove <id> [--output human|json|csv]
ffinder folders rebuild <id> --force [--output human|json|csv]
ffinder search [--limit <n>] [--offset <n>] [--timeout-ms <n>] [--output human|json|csv|paths] [--] <query>
ffinder rebuild <target> --force [--output human|json|csv]
ffinder diagnostics collect [--output human|json|csv]
ffinder diagnostics repair-plan [--output human|json|csv]
ffinder diagnostics bundle <output-dir> [--include-log <log-file>]... [--output human|json|csv]
ffinder alpha-triage summarize --issue <id> <category> <severity> <title> [--issue ...] [--output human|json|csv]
ffinder v1-regression check [--output human|json|csv]
ffinder profile default-path [--local-app-data <dir>] [--output human|json|csv]
ffinder profile show <profile-file> [--output human|json|csv]
ffinder profile record-search <profile-file> <query> [--history-limit <n>] [--output human|json|csv]
ffinder profile add-filter <profile-file> <name> <query> [--output human|json|csv]
ffinder profile add-bookmark <profile-file> <name> <path> [--output human|json|csv]
ffinder file-list export <file-list-file> [--source <source>] <path>... [--output human|json|csv]
ffinder file-list import <file-list-file> [--output human|json|csv]
ffinder scan <drive-root>
```

## Output Modes

- `human`: key/value lines for terminals and simple scripts.
- `json`: one JSON object followed by a newline. Field names are stable for Phase 06.
- `csv`: header row plus RFC-style escaped fields. Values containing commas, quotes, carriage returns, or newlines are quoted and quotes are doubled.
- `paths`: search-only path output, one result path per line.

## Exit Codes

| Code | Name | Meaning |
|---:|---|---|
| 0 | success | Command completed successfully. |
| 1 | internal_error | Unexpected local or protocol error. |
| 2 | usage | Invalid command, missing argument, unsupported output mode, or missing `--force` for rebuild. |
| 3 | service_unavailable | The service IPC endpoint is unavailable or unsupported on the current platform. |
| 4 | invalid_query | Query syntax, page limit, or request-size error reported by the service. |
| 5 | no_results | Search completed successfully but returned no rows. |
| 6 | permission_denied | Service rejected the request as unauthorized or not explicitly confirmed. |
| 7 | cancelled | Search was cancelled or the cancellation request failed. |

## Examples

```powershell
ffinder status --output json
ffinder volumes --output csv
ffinder folders --output json
ffinder folders add docs-root D:\shared\docs --output json
ffinder folders rebuild docs-root --force --output json
ffinder folders remove docs-root --output json
ffinder search "src ext:rs" --limit 50 --offset 0 --output paths
ffinder search "name:report" --output json
ffinder search "type:picture size:>5MB" --limit 20
ffinder search "ext:pdf,docx report" --output paths
ffinder search report -draft --limit 20
ffinder search --output paths -- $query
ffinder search "regex:^report-[0-9]+\.txt$ type:file" --timeout-ms 1000 --output json
ffinder rebuild C:\ --force --output json
ffinder diagnostics collect --output json
ffinder diagnostics repair-plan --output json
ffinder diagnostics bundle .\ffinder-support-bundle --include-log .\ffinder-service.log --output json
ffinder alpha-triage summarize --issue A-1 correctness critical "query returns stale deleted rows" --output json
ffinder v1-regression check --output json
ffinder profile default-path --output json
ffinder profile record-search .\profile.ffprofile "src ext:rs" --history-limit 20 --output json
ffinder profile add-filter .\profile.ffprofile "Rust sources" "ext:rs path:src" --output json
ffinder profile add-bookmark .\profile.ffprofile "Workspace" "D:\depot\FFinder" --output json
ffinder profile show .\profile.ffprofile --output json
ffinder file-list export .\files.fflist --source manual "D:\depot\FFinder\Cargo.toml" --output json
ffinder file-list import .\files.fflist --output json
```

## Cancellation

`search` uses `--timeout-ms` to bound the wait for search results after negotiation. Zero requests immediate cancellation. Ctrl+C and timeout send a cancellation request for the active search. Connection setup and delivery of the cancellation can take additional time. Completed searches no longer accept cancellation. `modified:` filters compare the file's UTC modification date.

## Bounded Regex Queries

Search queries may include `regex:<pattern>` for filename/path metadata matching. Regex patterns are capped at 128 bytes, must compile successfully, and are evaluated case-insensitively against normalized name and path text. Regex mode remains subject to normal page limits and cancellation through `--timeout-ms` or Ctrl+C.

Regex mode does not search file contents or Windows properties.

## Service Unavailable

When the service is not running, the CLI exits with code `3` and prints an actionable error:

```text
status=error
code=service_unavailable
message=service unavailable: ...; start the FFinder service and retry
```

This is the expected daemon-not-running behavior for scripts. A script should not parse local Windows pipe errors directly; use the stable exit code and `code=` or JSON `code` field.

## Rebuild Confirmation

`rebuild` requires `--force` before the CLI contacts the service. The command is intended for explicit operator action because rebuilds can be expensive and may discard stale index state. The service still makes the final authorization decision.

## Folder Roots

`folders` lists folder fallback roots reported by the service. `folders add <id> <path>`, `folders remove <id>`, and `folders rebuild <id> --force` are service-backed IPC commands: the CLI negotiates the protocol version first, then sends the request to the service. The CLI does not edit the folder-root config store directly and does not bypass service-side authorization.

Add/remove do not scan automatically. `folders rebuild` explicitly runs the configured folder scanner, updates the service search generation with indexed folder rows, and returns the indexed entry count. Rebuilt roots remain `stale` because Phase 08 still lacks watcher/reconciliation guarantees. ServiceCore has a file-backed integration path for the project-owned folder-root config format, but production service-host lifecycle wiring is still later work.

## Diagnostics

`diagnostics collect` is a read-only service-backed command. It negotiates the IPC protocol once, requests service status, requests folder-root state, and returns a combined service-health report. It is intended for support scripts that need volume freshness, dirty reasons, stale/offline folder roots, generation, and client SID in one stable output.

`diagnostics repair-plan` is also read-only. It uses the same status and folder-root state to print recommended operator actions such as `rebuild_volume`, `inspect_volume`, `rescan_folder`, or `check_folder`. It does not send rebuild, scan, repair, or mutation IPC requests.

`diagnostics bundle <output-dir>` writes a local support bundle with:

- `FFINDER-DIAGNOSTICS.txt`: project-owned manifest identifying the bundle format and privacy boundary.
- `service-state.json`: the same JSON snapshot produced by `diagnostics collect`.

Use `--include-log <log-file>` to include explicit caller-provided logs under `logs/`. Each included log must be a regular file no larger than 1 MiB. Log file names are sanitized before copying into the bundle.

The diagnostics commands do not repair indexes, start scans, rebuild roots, read local profile files, include search results, discover logs automatically, or enable telemetry.

## Local Profile And File Lists

`profile` commands read and write project-owned profile text files. `record-search` is an explicit opt-in history write; if the profile does not exist, it creates one with history enabled up to `--history-limit`. `add-filter` and `add-bookmark` update the same local profile file.

`profile default-path` reports the default local profile path policy. On Windows it resolves `%LOCALAPPDATA%\FFinder\profile.ffprofile`; tests may pass `--local-app-data <dir>` for deterministic output. The command only reports the path and does not create, read, or write the profile file.

`file-list` commands read and write project-owned file-list text files. Export rows contain a path and caller-supplied source label. These commands do not query the service, do not validate path existence, and do not bypass service authorization for search or rebuild operations.

## Alpha Issue Triage

`alpha-triage summarize` is a local Phase 10 utility for summarizing alpha feedback into V1 planning categories. Each `--issue` row contains an id, category, severity, and title. Supported categories are `correctness`, `performance`, `ux`, `packaging`, and `feature`. Supported severities are `critical`, `high`, `medium`, and `low`.

The summary reports category counts, high-priority issue count, and `blocks_v1_candidate`. High-priority correctness, performance, and packaging issues block a V1 candidate; UX and feature issues are counted but do not automatically block that gate. The command does not contact IPC, fetch remote issue trackers, persist issue data, or create regression tests automatically.

## V1 Regression Gate

`v1-regression check` is a local Phase 10 utility that runs deterministic V1 readiness gates without contacting IPC. The current gates cover query-engine operation budgets, bounded regex operation budgets, user-profile format roundtrip behavior, and file-list format roundtrip behavior.

This command is a regression scaffold, not a substitute for full release verification. It does not run live filesystem smoke tests, installer tests, ReFS manual validation, wall-clock latency benchmarks, memory baselines, or service repair workflows.

## Current Limitations

- Real indexing service installation is not part of Phase 06.
- Folder root add/remove/rebuild commands are wired to CLI/service IPC, and ServiceCore has a file-backed config integration path. Production service-host lifecycle wiring, watcher hosting, and periodic reconciliation are not complete.
- `diagnostics bundle` includes only manifest, service-state snapshot, and explicit `--include-log` files; it does not discover logs automatically or capture search results.
- `diagnostics repair-plan` recommends actions only; it does not execute repairs.
- `alpha-triage` is local issue classification only; remote issue ingestion and automatic regression-test generation are not implemented.
- `v1-regression check` runs deterministic local gates only; it does not replace full release verification or measured hardware benchmarks.
- `regex:` applies to filename/path metadata only and currently has deterministic operation-count gates, not wall-clock latency or memory budgets.
- `scan` remains a bounded Phase 01 NTFS proof of concept and is not the production privilege model.
- Service installation and production service-host lifecycle are later-phase work.
