# V1 Power Features Foundation

Status: Phase 10 foundation slice

This document describes the first V1 hardening/power-feature boundary: project-owned local user-profile data for history, saved filters, bookmarks, and file-list export/import.

## Scope

Implemented in `crates/user-profile`:

- optional search history;
- optional run/open history;
- saved filters;
- bookmarks;
- versioned file-list export/import rows.

This is a local data-format and state-model boundary only. It does not bypass the service, query the index directly, install shell hooks, or add content indexing.

## Privacy Model

Search and run history can reveal sensitive filenames, paths, and intent. The profile model supports history-disabled mode, and disabled history records no search or run entries.

Callers must make history behavior clear before wiring this into persistent GUI or CLI surfaces. Until that wiring exists, preview packages must not claim end-user history persistence.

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

## Current Limits

- No GUI or CLI persistence wiring is included in this slice.
- No automatic profile file location is defined yet.
- No encryption or OS credential-store integration is included.
- No shell context menu integration is included.
- Regex mode, ReFS hardening, advanced sort fields, and diagnostics expansion remain later Phase 10 work.

## Verification

Focused tests cover:

- disabled history privacy behavior;
- most-recent history deduplication and capacity trimming;
- saved filter/bookmark text roundtrip;
- file-list export/import roundtrip;
- unsupported file-list format rejection.
