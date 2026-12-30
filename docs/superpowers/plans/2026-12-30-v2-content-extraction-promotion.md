# V2 Capability Promotion Plan — On-Demand Content Extraction (0.8.0 B3)

## Goal

Promote bounded, on-demand, interactive content extraction from prototype/model-only status to a restricted out-of-process runtime worker for FFinder 0.8.0 Milestone B (T2). Background content indexing remains **prohibited and disabled**.

Capability:

- Property/content extraction (on-demand client-side only; NO background content indexing)

## Required Preconditions

- [x] Threat model is reviewed and linked ([ADR 0015](../../adr/0015-isolated-extraction-and-local-search.md), [ADR 0013](../../adr/0013-reading-file-contents-on-request.md), [independent review](2026-12-28-file-tools/review.md)).
- [x] Explicit opt-in storage and UX are defined (no background opt-in; every scan requires an explicit **Start** click on a reviewed candidate list).
- [x] Service authorization boundary is defined and tested (indexing service never receives `content:` terms, never reads file contents, and never gains new IPC 9 authority).
- [x] Persistence, migration, rollback, and cleanup behavior are defined (zero persistent content cache, zero stored snippets, zero query history persistence; rollback disables B3 dispatch and rejects `content:` locally without broadening metadata queries).
- [x] Failure isolation and cancellation behavior are defined (one child per extraction request inside a Job Object with `KILL_ON_JOB_CLOSE`, 1 active process, 128 MiB memory, UI limits, Low-IL restricted token, 3-handle allowlist `[stdin, stdout, NUL stderr]`, 5 s deadline, `TerminateJobObject` with `TerminateProcess` fallback on timeout/cancel).
- [x] Release acceptance criteria are documented (see [b-search.md](2026-12-28-file-tools/b-search.md) and [file tools plan](2026-12-28-file-tools.md)).
- [x] Known limitations and troubleshooting docs will be updated with Milestone B.

## Comparison Against `v2-advanced` Model Policy

| Setting | `v2-advanced` model (2 s text-only) | Approved 0.8.0 B3 runtime policy |
| --- | --- | --- |
| Isolation | Out-of-process only | Restricted child (`ffinder.exe extract-worker`), Low-IL (`S-1-16-4096`) `DISABLE_MAX_PRIVILEGE` token + Job Object + 3-handle allowlist `[stdin, stdout, NUL stderr]` |
| Extensions | `txt`, `md`, `log` | Plain text allowlist streamed in-process after `checked::item`; documents (`pdf`, `docx`, `pptx`, `xlsx`, `odt`, `ods`, `odp`) strictly in isolated worker |
| Input limit | 16 MiB | 32 MiB plain text (1 GiB/job); 8 MiB per document |
| Timeout | 2,000 ms | **5,000 ms** per document (user approval 2) |
| Memory limit | 128 MiB | **128 MiB** Job Object limit |
| Expanded / excerpt | — | 1 MiB expanded text, 64 KiB excerpt, 4 KiB snippet |
| Archive depth | 0 | 0 for content search (no nested extraction) |

## First Tests

Add focused failing tests before production runtime code:

- [x] Capability does not run automatically during live typing, tab restore, smart-folder evaluation, or preview (`submit_search_mode` leaves debounced `content:` edits idle; `content::tests::scan_requires_explicit_start_and_honors_cancel` verifies zero content reads before Start).
- [x] Direct `extract-worker` launch without pipe fails closed (`extract_worker::direct_worker_launch_without_pipe_fails_closed`).
- [x] Missing isolation/pipe refuses document extraction without in-process fallback.
- [x] Pre-cancel and `Duration::ZERO` deadline terminate via `TerminateJobObject` with `TerminateProcess` fallback and reap handles (`extract_worker::restricted_worker_extracts_valid_and_isolates_failures`; note: live OS-level mid-flight hang test remains manual).
- [x] Malformed PDF, image-only PDF, oversized ZIP (>4,096 entries), encrypted office doc, XML with DOCTYPE, excerpt truncation (>64 KiB), nested ODF/CData, and oversized response frame are isolated and do not stop the next input (`extract::tests::document_failure_does_not_stop_the_next_input`).
- [x] No `content:` query, document text, or snippet reaches IPC, index, profile, or logs.

## Implementation Boundary

- `crates/ffinder-app/src/extract.rs` owns the restricted process launch, Job Object, restricted token, anonymous pipes, and bounded framing. No raw OS handles, pointers, or unvalidated buffers cross outside `extract.rs`.
- `crates/ffinder-gui/src/content.rs` stays `#![forbid(unsafe_code)]`, consumes safe typed extraction results, streams plain-text matches incrementally, and clears snippets on close or replacement.

## Verification Plan

- [x] Focused crate tests (`ffinder-query-engine`, `ffinder-ipc`, `ffinder-gui`, `ffinder-app`).
- [x] `role_dispatch` test covering `extract-worker`.
- [x] `scripts/verify-rust.ps1`, `scripts/test-release-packaging.ps1`, `git diff --check`.
- [x] Independent review sub-agent before pushing Milestone B.

## Rollout Decision

On-demand interactive action only, behind explicit **Start** confirmation per scan. Background content indexing remains disabled and unimplemented.
