# B · Content, tags and comparison implementation plan

> **For agentic workers:** Follow the [execution sequence and safety gates](../2026-12-28-file-tools.md#how-to-execute-one-task) using `superpowers:subagent-driven-development` or `superpowers:executing-plans` when implementation is authorized.

**Goal** — Find a phrase without persisting it, organize files without rewriting them, and compare two explicit paths.

**Architecture** — Split local clauses before IPC. Reuse the current metadata service for candidate retrieval, apply tags locally and use bounded readers only after confirmation.

**Tech stack** — Rust 2024 on Windows x64, MSVC and the existing egui application.

## Global constraints

Apply the [shared constraints](../2026-12-28-file-tools.md#global-constraints) and [tool contracts](../../specs/2026-12-28-file-tools-design.md#contracts-shared-by-the-tools). Paths below are relative to the repository. Tests run on disposable fixtures. New files are proposed. All checks are local.

### B1 · Local query clauses and complete candidate enumeration

**Change** [query-engine/src/lib.rs](../../../../crates/query-engine/src/lib.rs), [GUI dispatch](../../../../crates/ffinder-gui/src/lib.rs), [navigation](../../../../crates/ffinder-gui/src/navigation.rs), [search_view](../../../../crates/ffinder-gui/src/search_view.rs), [settings](../../../../crates/ffinder-gui/src/settings_view.rs) and [files](../../../../crates/ffinder-gui/src/files.rs). Add `crates/ffinder-gui/src/candidates.rs` and parser coverage in `crates/query-engine/tests/parser.rs`.

- [ ] Write `split_local_terms_preserves_metadata_spans` against the examples below. Use the same lexical limits, quoting and source ranges as ordinary parsing. Extend the scanner only for a dedicated client entry point. Keep the existing public metadata parser and CLI diagnostics for previously unsupported fields. Make the parser classify incomplete local clauses before dispatch.
- [ ] Return a typed result distinguishing ordinary metadata, local filter request, incomplete input and diagnostic. Preserve quoted phrases byte-for-byte. The GUI stores the original expression for editing. The wire uses the metadata expression only. Check both the GUI's synchronous and queued routes. Never log the full query on parse failure.
- [ ] Add a recording fake transport in `candidates::tests::local_values_never_reach_ipc`. Exercise typing, Enter, a filter edit, tab restore, saved search, reconnect and automatic refresh. Assert that an unconfirmed content query causes no file opens, sends no local clause to the service and never appears in saved searches or histories. Validate existing profile strings on read as untrusted input.
- [ ] Obtain metadata through a separate bounded worker using `GuiIpcClient`. Carry raw next offsets, immutable sort and preferences, job number and expected generation. Typed searches use `Search` replies. Empty browsing uses `FilePage` and its total. Never truncate silently, mix generations or infer that the table contains all results. For an explicit directory search use the existing quoted `within` predicate and only indexed candidates. For user-selected nonindexed folders require a separate visible enumeration step and reviewed boundaries.
- [ ] Test `candidate_offset_uses_service_rows_not_local_matches` with 1,201 service rows where only the last matches. Include pages shortened to fit the 64 KiB wire bound, repeated offsets, correction changes, cancellation, offline roots and a stale reply after switching tabs. Reject a partial list before a mutation. For read-only scans, label partial coverage and offer narrowing. Run parser, IPC and GUI tests and commit.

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

- [ ] Test `tags::tests::rename_tag_keeps_bindings_and_file_names`. Assign two colors and names, rename a tag and delete a second. Only the catalog may change. Cover empty names, duplicates differing by case, quotes, reserved separators, name length and the 10,000-binding limit. Specify whitespace trimming and invariant case matching. Retain the original spelling for display.
- [ ] Persist stable tag IDs, name, optional color, revision and bindings keyed by observed path, volume, file ID and creation evidence. Reuse collection locking and version checks. List unresolved entries separately and support explicit reattachment, removal, clear and an accessible color-independent editor.
- [ ] On A4 success resolve the exact original path and old identity, verify the destination identity again and update affected references only. If the catalog is unavailable, report the filesystem result separately and leave unresolved bindings for repair. Never roll back valid file changes solely for a metadata write failure. A copy does not inherit tags automatically.
- [ ] Test `replacement_and_alias_do_not_inherit_tags` with hard links, name reuse, removable volume changes, externally moved files, inaccessible files, missing IDs, simultaneous writers and crash recovery. When a reliable identity is unavailable, refuse new durable binding with an explanation. Re-evaluate old entries when opening a smart folder.
- [ ] Validate an expression combining tags, metadata and content after pagination. A reused or deleted tag name cannot silently change what a saved search selects. Run profile, parser and GUI tests and commit.

### B3 · On-demand content scans

**Add** `crates/ffinder-gui/src/content.rs`. Reuse [preview decoding](../../../../crates/ffinder-gui/src/preview.rs) and [document readers](../../../../crates/ffinder-gui/src/preview/documents.rs) as bounded extraction components. For untrusted formats use an isolated application worker owned by `crates/ffinder-app/src/extract.rs` with explicit dispatch in `crates/ffinder-app/src/{lib,main}.rs`. Keep the pilot limited to text until the extractor gate passes.

- [ ] Add `content::tests::scan_requires_explicit_start_and_honors_cancel`. Use a reader that counts opens. A pasted or restored query must not read files. Clicking Start on a reviewed manifest may open only eligible members. After cancellation do not open the next file or display late hits.
- [ ] Match literal text within one line. Decode UTF-8 and BOM-marked UTF-16 incrementally, carrying incomplete characters and split CRLF. Bound line handling with a rolling match window. Keep source offsets for highlights, cap snippets and count skipped or partial files. Test a match on every buffer boundary, mixed case, missing final newline, binary NULs, a giant line, invalid encodings, a changing file and denied access. No regex execution in the first content slice.
- [ ] Show the reviewed scope, exclusions, approximate byte budget, progress, per-reason counts and up to 1,000 hits. Preserve paths only for the open tool and its explicitly chosen actions. A result opens a bounded viewer at the matching line or at the extracted fragment, with revalidation before reading. Clear snippets on close and when a new job replaces them.
- [ ] Write the promotion record using [the existing template](../v2-capability-promotion-template.md) before activating document scans. Document the trusted launcher, the restricted child, read-only verified input, bounded output, private per-run transport, no inherited unrelated handles, no network and process-tree cancellation. Reuse existing extraction size limits. A worker launched without its expected local parent channel must fail closed. No files enter command lines or persistent caches. Set a five-second per-document deadline and a 128 MiB memory limit. Skip the document if isolation cannot be guaranteed.
- [ ] Test `document_failure_does_not_stop_the_next_input` using malformed PDF, image-only PDF, oversized ZIP, encrypted office file, unsupported XML, incomplete text, oversized response and a stalled child. Enforce live limits as well as preflight checks. A partial preview yields **No match in excerpt**. Check cancellation releases handles and no query, document text or snippet appears in the index or profile. Run app and GUI tests, then commit.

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
- [ ] Show side labels, Swap, text hunk navigation and byte verification. Cap the line edit algorithm at 20,000 lines per side and two million work steps. Stop expensive comparisons with a useful binary or summary fallback. Folders use current local enumeration with an explicit recursion and exclusions review. Match relative components conservatively. Ambiguous case collisions produce unknown rows.
- [ ] Show status filters, totals and a report preview. Export to a new UTF-8 JSON file with properly encoded relative paths, side labels, time, verification level and omissions. No absolute root paths or contents without a separate explicit choice. Never interpret filenames as markup or executable text.
- [ ] Test `compare::tests::copy_rechecks_both_sides_after_swap`. Create a target after preview. Require the no-overwrite check and keep the original file. Repeat with a stale source, failed verification, cancelled subtree, missing folder and a changed generation. Re-enumerate affected sides after a successful copy.
- [ ] For external viewing, expose an action only after D1–D2 validate a comparison provider. Run local tests and commit.

### Commands and exit evidence

```powershell
cargo test -p ffinder-query-engine --test parser
cargo test -p ffinder-user-profile
cargo test -p ffinder-ipc --test protocol
cargo test -p ffinder-gui --lib
cargo test -p ffinder-app --lib
cargo test -p ffinder-app --test role_dispatch
```

Run the [common checks](../2026-12-28-file-tools.md#release-and-safety-gates). In a temporary profile, verify disabled histories, disappearing devices, hard links and tabs with repeated page refresh. Inspect saved files for unique test strings to prove content clauses and snippets were not persisted. Rollback hides B commands, leaves user catalogs intact, and rejects local-only clauses without broadening them. Keep ordinary metadata search and the old profile format working.
