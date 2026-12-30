# B · Content, tags and comparison implementation plan

> **Status (0.8.0):** Implemented and verified in commits `780958a` (Pre-B + B1), `3dd0c09` (B2), `a6bd0a9` (B3), `fc784ba` (B4), plus Milestone B review fixes. Note: Low-IL `DISABLE_MAX_PRIVILEGE` worker token (`S-1-16-4096`) blocks writes and Medium-IL IPC; `WRITE_RESTRICTED` with `S-1-5-12` fails `user32.dll` initialization (`0xc0000142`) in the unified GUI binary (documented in ADR 0015 and known limitations). Live OS-level stalled-worker hangs, two-account isolation, and physical desktop checks remain manual.

> **For agentic workers:** Follow the [execution sequence and safety gates](../2026-12-28-file-tools.md#how-to-execute-one-task) using `superpowers:executing-plans` when implementation is authorized.

**Goal** — Find a phrase without persisting it, organize files without rewriting them, and compare two explicit paths.

**Architecture** — Split local clauses before IPC. Reuse the current metadata service for candidate retrieval, apply tags locally and use bounded readers only after confirmation.

**Tech stack** — Rust 2024 on Windows x64, MSVC and the existing egui application.

## Global constraints

Apply the [shared constraints](../2026-12-28-file-tools.md#global-constraints) and [tool contracts](../../specs/2026-12-28-file-tools-design.md#contracts-shared-by-the-tools). Paths below are relative to the repository. Tests run on disposable fixtures. New files are proposed. All checks are local.

### B1 · Local query clauses and complete candidate enumeration

**Change** [query-engine/src/lib.rs](../../../../crates/query-engine/src/lib.rs), [GUI dispatch](../../../../crates/ffinder-gui/src/lib.rs), [navigation](../../../../crates/ffinder-gui/src/navigation.rs), [search_view](../../../../crates/ffinder-gui/src/search_view.rs), [settings](../../../../crates/ffinder-gui/src/settings_view.rs) and [files](../../../../crates/ffinder-gui/src/files.rs). Add `crates/ffinder-gui/src/candidates.rs` and parser coverage in `crates/query-engine/tests/parser.rs`.

- [ ] Write `split_local_terms_preserves_metadata_spans` against the examples below. Use the same lexical limits, quoting and source ranges as ordinary parsing. Extend the scanner only for a dedicated client entry point. Keep the existing public metadata parser and CLI diagnostics for previously unsupported fields. Detect both local fields in B1 but keep unsupported local portions blocked until B2 and B3 land. Require complete local tokens with a bare or one quoted single-line value. Reject empty, partial or adjacent malformed values and every negation form (`-tag:x`, `- content:x`, `NOT tag:"two words"`). Check byte spans after multibyte input. Ensure `"content:x"` and `path:"folder tag:x"` stay ordinary.
- [ ] Return a typed result distinguishing ordinary metadata, local filter request, incomplete input and diagnostic. Preserve quoted phrases byte-for-byte. The GUI stores the original expression for editing. The wire uses the metadata expression only. Check both the GUI's synchronous and queued routes. Map metadata diagnostics to original offsets. Replace the space splitting in `active_filter` and `with_filter` for local queries with token edits. Test `content:"uses type:file here"` with chips, suggestions and the filter dialog. Never log the full query on parse failure.
- [ ] Add a recording fake transport in `candidates::tests::local_values_never_reach_ipc`. Exercise typing, Enter, a filter edit, tab restore, saved search, reconnect and automatic refresh. Assert that an unconfirmed content query causes no content reads, sends no local clause to the service and never appears in saved searches or histories. Apply the guard at save, load and replay, including direct `save_current_search_filter` and settings routes. Reject malformed local queries before scheduling requests. Key the worker by the original expression and scope, separately from the stripped wire text. Do not feed stripped responses into `render_frame`'s ordinary query equality check.
- [ ] Use a separate bounded `GuiIpcClient` worker with distinct cancellation IDs per process, window, job and page. Allow one outstanding page so typing can continue. Cancel pending IPC and discard late replies. Freeze scope, root status and exclusions, tag revision, sort including relevance, preferences and resolved date ranges. Rewrite relative dates to absolute inclusive endpoints with the same parser before paging and recheck length limits. Fit the encoded request in 64 KiB with at most 200 preferred paths. Reject or reduce preferences once before starting and disclose changed ordering. Never change them mid-scan.
- [ ] Implement the paging rules below. For indexed descendants use quoted `within` plus component-wise root verification. For a nonindexed folder offer a distinct reviewed local walk with A2, respecting exclusions. Never drop metadata terms to fall back to a walk. Add Current query to earlier compatible actions through this collector, then apply their own smaller caps. A changing or unverifiable source cannot authorize a whole-query mutation.
- [ ] Test `candidate_offset_uses_service_rows_not_local_matches` with 1,201 service rows where only the last matches. Include pages shortened to fit the 64 KiB wire bound, repeated or gapped offsets, changing totals, partial previews, midnight, changing rules, correction changes, cancellation, offline roots, a stale reply after switching tabs and a restart reusing a generation. Test two windows and a 64 KiB request overflow. Reject a partial list before a mutation. For a read-only limit, label partial coverage and offer narrowing. Discard inconsistent jobs. Run parser, IPC and GUI tests and commit.

**Paging rules for IPC 9** ([replies](../../../../crates/ipc/src/lib.rs), [frame shortening](../../../../crates/ipc/src/work.rs), [typo correction](../../../../crates/query-engine/src/typo.rs))

- Start at zero and accept only the expected reply for this request. Use checked offsets and actual received counts before local filtering. Reject wrong kinds, excess rows, duplicate paths, nonprogress, gaps, cancellation and errors.
- Typed `Search` uses ≤1,000 rows per request. A present `next_offset` must equal the requested offset plus a positive row count. `None` ends the search. An empty continuation after an advertised next page is inconsistent. `corrected` contains display words only. On the first correction, ask whether to accept those results. If accepted restart at zero with the **original** request and require that exact correction on every page. Never submit the display words as a query. Test a typo with a negation, quoted phrase, root and extension.
- Empty `FilePage` lists files only. Request `FILE_PAGE_SIZE`, require stable `total`, refuse `preview`, and stop precisely at total. An empty first page with zero total is valid. An early empty page or overshoot is invalid. Active scanning or unhealthy roots require a visible coverage warning and block whole-query writes.
- Compare generations and root state throughout and again before review. Reject detected reconnects. A generation may recur after restart. Before claiming a complete multi-page set verify continuity of the serving process through a reviewed transport check. Without it label coverage uncertain and require a new explicit selection for writes. Do not alter the wire protocol on assumption alone.

| GUI query | Metadata sent | Local outcome |
| --- | --- | --- |
| `"tag:work" -draft` | Unchanged | Ordinary literal |
| `tag:"Tax 2026" ext:pdf` | `ext:pdf` | Match one tag after current identity verification |
| `tag:work tag:legal` | None | Intersect verified tag bindings, including folder bindings |
| `content:"red fox" tag:work ext:txt` | `ext:txt` | Tags first, then explicit content scan |
| `content:"red fox"` | No unconstrained request | Choose files or scope first |
| `-content:x`, `tag:`, two content terms | None | Local diagnostic |

### B2 · Tag catalog

**Add** `crates/user-profile/src/tags.rs` and `crates/ffinder-gui/src/tags.rs`. Extend A2's stable storage discipline, A4's verified change results and B1's local filtering. Keep tag state out of `SearchRequest.preferred`, recent paths, filename text and NTFS streams.

- [ ] Test `tags::tests::rename_tag_keeps_bindings_and_file_names`. Assign two colors and names, rename a tag and delete a second. Only the catalog may change. Cover empty names, duplicates differing by case, quotes, reserved separators, name length and the 10,000-binding limit. Trim outer whitespace. Compare the Unicode lowercase form without locale-dependent sorting. Limit names to 128 UTF-8 bytes, rejecting empty names, control characters, quotes and colons. Quote names containing spaces when generating queries. Retain the original spelling for display.
- [ ] Persist stable tag IDs, name, optional color, revision and bindings keyed by observed path, volume, file ID and creation evidence. Reuse collection locking and version checks. When restoring a tagged search, retain its ID mapping through tab changes and refresh. Recheck the catalog revision before using results. List unresolved entries separately and support explicit reattachment, removal, clear and an accessible color-independent editor.
- [ ] Snapshot bindings by exact old path and identity **before** a verified rename or move. On success recheck destination identities, then apply the map simultaneously under a catalog revision check. Test swaps, case changes, move, undo and interrupted recovery. Never look up identity at a vacated path. On conflict report filesystem success separately and offer repair. Never roll back valid file changes solely for a metadata write failure. A copy does not inherit tags automatically.
- [ ] Test `replacement_and_alias_do_not_inherit_tags` with hard links, name reuse, removable volume changes, externally moved files, inaccessible files, missing IDs, simultaneous writers and crash recovery. When a reliable identity is unavailable, refuse new durable binding with an explanation. Re-evaluate old entries when opening a smart folder.
- [ ] Save tagged searches in the tag catalog as expression spans bound to stable tag IDs. Regenerate names with quoting after a rename. On delete, reuse or missing identity block evaluation pending explicit repair. Never write these records into the legacy text-only filter format. Test simultaneous edits, a cleared store, reopening after recreation, and combined tags, metadata and content after pagination. Run profile, parser and GUI tests and commit.

### B3 · On-demand content scans

**Add** `crates/ffinder-gui/src/content.rs`. Reuse [preview decoding](../../../../crates/ffinder-gui/src/preview.rs) and [document readers](../../../../crates/ffinder-gui/src/preview/documents.rs) as bounded extraction components. For untrusted formats use an isolated application worker owned by `crates/ffinder-app/src/extract.rs` with explicit dispatch in `crates/ffinder-app/src/{lib,main}.rs`. Start with A2-verified plain text once the read policy passes. Before any new isolated decoder runs, complete the promotion and role-dispatch tests below.

- [ ] Add `content::tests::scan_requires_explicit_start_and_honors_cancel`. Count metadata inspection separately from content access. Pasting or restoring an expression may populate metadata only. Clicking Start on a reviewed manifest may read only eligible members. After cancellation do not open the next file or display late hits.
- [ ] Match literal text within one line. Decode UTF-8 and BOM-marked UTF-16 incrementally, carrying incomplete characters and split CRLF. Apply a reviewed plain-text extension allowlist. Check binary NULs after decoding. Use a linear rolling matcher with Unicode lowercase expansion and source ranges for case-insensitive mode, exact scalars otherwise. Keep source offsets for highlights, cap snippets at 4 KiB and count skipped or partial files. Discard provisional hits on input change or invalid text. Test a match on every buffer boundary, mixed case, missing final newline, binary NULs, a giant line, invalid encodings, a changing file and denied access. No regex execution in the first content slice.
- [ ] Show the reviewed scope, exclusions, approximate byte budget, progress, per-reason counts and up to 1,000 hits. Charge actual bytes, including concurrent readers, against one job budget. Stop at limits, report unscanned files and distinguish a partial file from a complete miss. Preserve paths only for the open tool and its explicitly chosen actions. A result opens a bounded viewer at the matching line or at the extracted fragment, with revalidation before reading. Clear snippets on close and when a new job replaces them.
- [ ] Write the promotion record using [the existing template](../v2-capability-promotion-template.md) before implementing document scans. Explicitly review the requested extension allowlist and 5 s timeout against the current 2 s text-only model. Document the trusted launcher, the restricted child, read-only verified input, bounded output, private per-run transport, no inherited unrelated handles, no network and process-tree cancellation. Reuse existing extraction size limits. A worker launched without its expected local parent channel must fail closed. Pass no filenames, query or document bytes on command lines. Bound frames before allocation and tie each to an authorized input. Validate the response as untrusted data. No persistent caches. Subject to approval, set a five-second per-document deadline and a 128 MiB memory limit. Skip the document if isolation cannot be guaranteed.
- [ ] Test `document_failure_does_not_stop_the_next_input` using malformed PDF, image-only PDF, oversized ZIP, encrypted office file, unsupported XML, incomplete text, oversized response and a stalled child. Enforce live limits as well as preflight checks. Expose coverage for supported literal PDF streams, DOCX main body, PPTX first slide, XLSX shared strings and OpenDocument content XML. Strip presentation headings before matching. A partial preview yields **No match in excerpt**. Report unreadable or indeterminate extraction when encryption cannot be distinguished. Test matches inside, outside and across the excerpt boundary. Check cancellation releases handles and no query, document text or snippet appears in the index or profile. Run app and GUI tests, then commit.

```text
snapshot(query, roots, sort, preferences)
→ enumerate ordinary metadata without content terms
→ filter verified local bindings
→ display eligible, missing, unknown, bytes and caps
→ await Start
→ read authorized items with cancellation
→ report hits separately from partial and skipped inputs
```

### B4 · Compare and copy differences

**Add** `crates/ffinder-gui/src/compare.rs`. Reuse the shelf to select an ordered pair, B3's text decoding, the existing [duplicate byte comparison](../../../../crates/ffinder-gui/src/duplicates.rs) and A4–A6's destination review.

- [ ] Test `compare::tests::same_size_and_time_are_not_verified_equal` with different bytes, a matching pair, a one-byte final change and an unreadable child. A denied child cannot enter the missing-items set. Mixed kinds and a folder compared to its descendant cannot start a copy.
- [ ] Show side labels, Swap, text hunk navigation and byte verification. Cap the line edit algorithm at 20,000 lines per side and two million work steps. Stop expensive comparisons with a useful binary or summary fallback. Folders use current local enumeration with an explicit recursion and exclusions review. Enumerate both sides independently of index generations. Prove absence using complete listings of relevant parents. Propagate uncertainty through denied, filtered or interrupted descendants. Treat type conflicts as ineligible. Match relative components conservatively. Ambiguous case collisions produce unknown rows. Count inserted and removed lines separately, including final newline changes. Cap streamed verification at 4 GiB per job and mark unfinished rows unknown.
- [ ] Show status filters, totals and a report preview. Export to a new UTF-8 JSON file with properly encoded relative paths, side labels, time, verification level and omissions. Use A4 to publish without replacement. Test Unicode, quotes, control characters, warnings and an occupied output. Exclude absolute root paths, raw errors and file contents. Never interpret filenames as markup or executable text.
- [ ] Test `compare::tests::copy_rechecks_both_sides_after_swap`. Create a target after preview. Require the no-overwrite check and keep the original file. Test copying a different file under a new name, both directions, a stale source, failed verification, cancelled subtree, newly created parents and a changed root identity. Reuse A6 for missing directories and A4 for each final publish. Re-enumerate affected sides after a successful copy.
- [ ] For external viewing, expose an action only after D1–D2 validate a comparison provider. Run local tests and commit.

### Commands and exit evidence

```powershell
cargo test -p ffinder-query-engine --test parser
cargo test -p ffinder-user-profile
cargo test -p ffinder-ipc --test protocol
cargo test -p ffinder-ipc --test named_pipe_transport
cargo test -p ffinder-gui --lib
cargo test -p ffinder-app --lib
cargo test -p ffinder-app --test role_dispatch
```

Run the [common checks](../2026-12-28-file-tools.md#release-and-safety-gates). In a temporary profile, verify disabled histories, disappearing devices, hard links and tabs with repeated page refresh. Inspect saved files for unique test strings to prove content clauses and snippets were not persisted. Rollback hides B commands, leaves user catalogs intact, and rejects local-only clauses without broadening them. Keep ordinary metadata search and the old profile format working.
