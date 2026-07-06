# Alpha Issue Triage

Status: Phase 10 local scaffold

This document describes the first alpha issue triage boundary. It is a local, project-owned classifier for summarizing alpha feedback into the Phase 10 categories that decide whether V1 work should focus on correctness, performance, UX, packaging, or feature requests.

## Scope

The current implementation is intentionally modest:

- `crates/alpha-triage` defines alpha issue category, severity, issue, and summary report types.
- `ffinder alpha-triage summarize` accepts issue rows on the command line and prints a summary.
- The command is local only. It does not contact IPC, query GitHub, read private issue trackers, or bypass service authorization.
- High-priority correctness, performance, and packaging issues block a V1 candidate. High-priority UX and feature issues are counted but do not automatically block the V1 candidate gate.

## CLI

```powershell
ffinder alpha-triage summarize `
  --issue A-1 correctness critical "query returns stale deleted rows" `
  --issue A-2 ux medium "diagnostics label is unclear" `
  --issue A-3 feature low "add optional dark mode" `
  --output json
```

Supported categories:

- `correctness`
- `performance`
- `ux`
- `packaging`
- `feature`

Supported severities:

- `critical`
- `high`
- `medium`
- `low`

## Current Limits

This is not an issue tracker integration. It does not persist triage data, fetch remote issues, attach diagnostics bundles, or create regression tests automatically. Alpha-reported failures still need human review and explicit test cases before they count as resolved.
