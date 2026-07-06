# V1 Power Features Foundation

Status: Phase 10 foundation slice

This document describes the first V1 hardening/power-feature boundaries: project-owned local user-profile data for history, saved filters, bookmarks, and file-list export/import; read-only diagnostics; deterministic V1 regression gates; local alpha issue triage; bounded regex filename/path matching; and ReFS capability classification.

## Scope

Implemented in `crates/user-profile`:

- optional search history;
- optional run/open history;
- saved filters;
- bookmarks;
- versioned file-list export/import rows.

This is a local data-format and state-model boundary with scriptable CLI file utilities, explicit GUI profile-file controls, a read-only service diagnostics CLI snapshot, an explicit diagnostics support bundle, and a local alpha triage classifier. It does not bypass the service, query the index directly, install shell hooks, or add content indexing.

## Privacy Model

Search and run history can reveal sensitive filenames, paths, and intent. The profile model supports history-disabled mode, and disabled history records no search or run entries.

Callers must make history behavior clear before wiring this into automatic GUI persistence. The CLI `profile record-search` command is an explicit opt-in local history write to a caller-provided profile file. The GUI profile controls load/save saved filters and bookmarks only through an explicit profile file path.

The default profile path policy is `%LOCALAPPDATA%\FFinder\profile.ffprofile`. The CLI `profile default-path` command reports this path but does not create, read, or write the file.

## Project-Owned Formats

User profile text begins with:

```text
FFINDER-USER-PROFILE	1
```

File-list export text begins with:

```text
FFINDER-FILE-LIST	1
```

Rows are tab-separated and use percent escapes for tabs, newlines, carriage returns, and literal percent characters. Unknown headers or unsupported versions are rejected.

Minimal diagnostics bundles include `FFINDER-DIAGNOSTICS.txt`, which begins with:

```text
FFINDER-DIAGNOSTICS	1
```

The current diagnostics surface includes read-only collection, a read-only repair plan, and bundle export. Bundles write a manifest and `service-state.json`; optional logs are included only through explicit `--include-log <file>` arguments, capped at 1 MiB per log. The manifest records that search results, local profile data, and telemetry are not included.

Alpha issue triage is a local summary boundary only. The CLI accepts explicit issue rows and reports category counts plus a V1 blocker decision. It does not fetch remote issue trackers, persist issue data, or create regression tests automatically.

Bounded regex mode adds `regex:<pattern>` to the query engine. Patterns are capped at 128 bytes, validated at parse time, matched case-insensitively against normalized name/path metadata, and remain subject to the existing cancellation checks.

ReFS capability hardening classifies NTFS and ReFS USN-capable volumes separately. NTFS maps to 64-bit file identities, while ReFS maps to 128-bit file identities when `FILE_SUPPORTS_USN_JOURNAL` is present.

The local V1 regression gate is exposed as `ffinder v1-regression check`. It combines deterministic query/regex operation-count budgets with user-profile and file-list schema roundtrip checks. It does not contact IPC, run live filesystem smoke tests, execute repairs, or replace full release verification.

## Current Limits

- Automatic GUI profile persistence is not enabled yet.
- No encryption or OS credential-store integration is included.
- No shell context menu integration is included.
- Live ReFS enumeration/smoke verification, advanced sort fields, automatic log discovery, remote issue ingestion, and mutating repair commands remain later Phase 10 work.

## Verification

Focused tests cover:

- disabled history privacy behavior;
- most-recent history deduplication and capacity trimming;
- saved filter/bookmark text roundtrip;
- file-list export/import roundtrip;
- unsupported file-list format rejection.
- CLI profile and file-list commands operate on local files without sending IPC requests.
- CLI profile default-path reports the local app-data policy without reading or writing profile data.
- GUI profile controls load and save explicit local profile files without sending IPC requests.
- CLI diagnostics collection combines service status and folder-root state over existing IPC requests.
- CLI diagnostics repair-plan maps dirty/rebuild-required/stale/offline state to recommended actions without sending mutating IPC requests.
- CLI diagnostics bundle writes a manifest plus service-state snapshot, with optional explicit log copies, without search results, profile data, or telemetry.
- Alpha triage classifies local issue rows into Phase 10 categories, counts high-priority issues, and reports V1 blocker status without sending IPC requests.
- Query-engine parser/evaluator tests cover bounded regex parsing, invalid pattern rejection, metadata matching, cancellation, and deterministic operation-count budgets.
- WinFS tests cover NTFS/ReFS USN file identity classification and reject ReFS volumes that do not report USN journal support.
- V1 regression-suite tests cover the combined local gate over query budgets, regex budgets, user-profile format roundtrip, and file-list format roundtrip.
