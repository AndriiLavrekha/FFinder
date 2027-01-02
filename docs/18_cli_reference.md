# Command Line Reference

`ffinder.exe` is the window, the background program and the command line in one file. Use the command line for scripts and for finding faults. For daily use, read the [user guide](21_user_guide.md).

The program is not on your `PATH`. Run it in its `bin` folder, which is `%LOCALAPPDATA%\Programs\FFinder\bin` for an installed copy.

Commands that search or manage folders need the background program. Open FFinder or run `ffinder tray` first, under the same Windows account. The `profile`, `file-list`, `alpha-triage`, `v1-regression` and `scan` commands work without it.

## Start, stop and set up

With no arguments, `ffinder` opens search and shows its icon near the clock. `ffinder tray` shows only the icon.

```powershell
ffinder service [--pipe <segment>] [--folder-root-config <path>] [--request-limit <n>]
ffinder tray
ffinder gui
ffinder --version
ffinder mcp [--root <dir>]... [--allow-content] [--allow-archives] [--allow-tags] [--pipe <segment>]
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

- `gui` opens a window without an icon.
- `mcp` serves an AI client, see [the user guide](21_user_guide.md#mcp-server--local-read-only-api).
- `admin shutdown` stops the background program. Run it under the account that started it.
- `admin startup` and `admin cache` do the same as **Startup at Windows sign-in** and **Faster start** in Settings. Exit FFinder before you change the cache here. See [administration](22_admin_guide.md#saved-index).
- `admin service stop` and `uninstall` only remove a machine service of a very old build, and need an administrator. Installing or starting such a service is disabled.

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

`--json` is short for `--output json`. A search returns up to 50 results unless you set `--limit`.

## Output Modes

- `human`: key/value lines for terminals and simple scripts. This is the default.
- `json`: one JSON object followed by a newline. Scripts can rely on the field names.
- `csv`: header row plus RFC-style escaped fields. Values containing commas, quotes, carriage returns, or newlines are quoted and quotes are doubled.
- `paths`: search-only path output, one result path per line.

## Exit Codes

| Code | Name | Meaning |
|---:|---|---|
| 0 | success | Command completed successfully. |
| 1 | internal_error | Unexpected local or protocol error. |
| 2 | usage | Invalid command, missing argument, unsupported output mode, or missing `--force` for rebuild. |
| 3 | service_unavailable | The background program does not answer. |
| 4 | invalid_query | Query syntax, page limit, or request-size error reported by the service. |
| 5 | no_results | Search completed successfully but returned no rows. If a place is still being read, `message` names it. |
| 6 | permission_denied | The background program rejected the request as unauthorized or not explicitly confirmed. |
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
ffinder search "report modified:month" --output json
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
ffinder profile add-bookmark .\profile.ffprofile "Workspace" "D:\Projects\FFinder" --output json
ffinder profile show .\profile.ffprofile --output json
ffinder file-list export .\files.fflist --source manual "D:\Projects\FFinder\Cargo.toml" --output json
ffinder file-list import .\files.fflist --output json
```

## Search

The [search terms](21_user_guide.md#search) are the same as in the window, with these differences:

- `tag:` and `content:` do not work here. An unknown term ends with exit code 4.
- Results are in path order, not best match first.
- A minus sign before a word leaves it out. A query that comes from a variable goes after `--`, so that it is never read as an option.

**Pages.** Use `--limit` and `--offset`. A page can hold fewer results than you asked for. Continue at the returned `next_offset`. If the `generation` changes in between, the index changed: start the query again.

**Time limit.** `--timeout-ms` limits the wait for results, and **Ctrl+C** cancels. Both end with exit code 7. Connecting can take a little longer.

**Patterns.** `regex:<pattern>` works on names and paths, ignores case and holds up to 128 bytes. It does not search file contents.

**Dates.** `modified:` compares the date in local time.

## Service Unavailable

If the background program does not run, a command ends with exit code 3 and prints:

```text
status=error
code=service_unavailable
message=service unavailable: ...; start the FFinder service and retry
```

Scripts should check the exit code or `code`, not the message.

## Folders

`folders` lists the indexed places with their IDs. `folders add` and `folders remove` change the list, and `folders rebuild <id> --force` reads one place again and returns the number of entries. `rebuild <target> --force` does the same for a volume. The `--force` is there because a scan can take long.

The background program makes the change and decides whether it is allowed. The commands never edit its files.

A place is `fresh`, `stale` or `offline`. See [troubleshooting](23_troubleshooting.md#a-folder-is-offline-or-stale) for what they mean. A whole drive usually stays `stale`, because Windows protects some of its folders.

## Diagnostics

These commands change nothing in the index.

- `diagnostics collect` reports the state of the background program and of all places.
- `diagnostics repair-plan` suggests actions such as `rescan_folder` or `check_folder`. It does not run them.
- `diagnostics bundle <output-dir>` writes `FFINDER-DIAGNOSTICS.txt` and `service-state.json` to a folder. `--include-log <file>` adds a log of up to 1 MiB under `logs/`. FFinder adds no other logs, search results or settings.

The output can contain folder paths and the ID of your Windows account. Check it before you share it.

## Profiles and file lists

`profile` reads and writes a settings file that you name. `profile default-path` only prints where FFinder keeps yours. `record-search` creates the file if needed and writes a search into it. The window never records searches.

`file-list` saves a list of paths with a source label, and reads it back. It does not check that the files exist.

## For developers

- `alpha-triage summarize` counts issues that you type in. Categories are `correctness`, `performance`, `ux`, `packaging` and `feature`, and severities are `critical`, `high`, `medium` and `low`. It contacts no issue tracker.
- `v1-regression check` runs fixed tests of the query engine and the file formats. It measures no time or memory.
- `scan <drive-root>` is an early test of reading an NTFS drive directly. It needs an administrator and does not fill the index.
- `service` runs the background program by itself. `--pipe` and `--folder-root-config` keep a test apart from your own copy.
- The window and the background program use protocol version 9. The background program still answers older versions in their own format.
