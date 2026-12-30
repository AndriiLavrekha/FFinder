# C · Cleanup and archives implementation plan

> **For agentic workers:** Follow the [execution sequence and safety gates](../2026-12-28-file-tools.md#how-to-execute-one-task) using `superpowers:executing-plans` when implementation is authorized.

**Goal** — Help users recover space and collect or extract files without confusing suggestions with proof.

**Architecture** — Extend the existing disk space, duplicate and ZIP preview paths. Use A4 for output safety and the B3 isolation gate for new untrusted decoders.

**Tech stack** — Rust 2024 on Windows x64, MSVC and the existing egui application.

## Global constraints

Apply the [shared constraints](../2026-12-28-file-tools.md#global-constraints) and [tool contracts](../../specs/2026-12-28-file-tools-design.md#contracts-shared-by-the-tools). Paths below are relative to the repository. Tests run on disposable fixtures. New files are proposed. All checks are local.

### C1 · Cleanup suggestions

**Change** [space.rs](../../../../crates/ffinder-gui/src/space.rs), [duplicates.rs](../../../../crates/ffinder-gui/src/duplicates.rs) and [actions.rs](../../../../crates/ffinder-gui/src/actions.rs). Add `crates/ffinder-gui/src/cleanup.rs` and a narrowly scoped shortcut inspector in the Windows host. Reuse 0.7.0's three review searches.

- [ ] Test `cleanup::tests::denied_or_excluded_is_not_empty`. Include an empty folder, a hidden file, a denied listing, a junction, a removable volume, a shortcut to a missing local file and a shortcut to an unavailable share. Only a fully enumerated empty directory can be labelled empty. Do not follow links to decide.
- [ ] Offer separate cleanup cards for empty folders, broken shortcuts, large temporary files, installers, downloads and build directories. Preserve the existing 90-day installer and download and 100 MB temporary-file thresholds as visible proposed defaults. Use B1 for candidates and A2 for current eligibility. A `path:Downloads` substring is only a hint. Require an actual reviewed downloads root for cleanup. Search build names such as `target`, `bin` and `obj` only within user-selected project roots. Show contextual warnings about repositories, source files and rebuild cost. Do not assume a directory can be recreated.
- [ ] Inspect local shortcut metadata passively, with no resolution prompts, network lookup, execution or icon loading from arbitrary targets. Mark every unknown or unavailable target as unverified. Only a definitive local missing-target result can be a broken shortcut. Review a bounded passive reader and its isolation before use. If that cannot be established, leave shortcut inspection unavailable. The selectable file is the shortcut itself.
- [ ] Require explicit per-item selection of eligible regular files only. Protect system, program, FFinder data and active work areas. Keep empty folders and build directories inspection-only with Reveal. The shell can recursively delete a folder that gained a child after inspection. Never pass a tree or a shortcut's target to cleanup.
- [ ] Use A4's lock and ADR 0012's Recycle Bin-only confirmation with Cancel focused. Recheck identity, type, current rule, exclusions and group keepers after confirmation. Stop on change. Disclose the shell's path race and obtain a specific risk decision before enabling new cleanup writes. Process one file at a time or collect verified per-item outcomes. A failed or aborted shell call leaves uncertain rows for refreshed review, never a successful batch or an automatic retry.
- [ ] Verify `cleanup::tests::changed_candidate_stays_put` with a file appearing after review. Also test a repaired shortcut, newly modified installer, protected path, changed download root, Cancel, failed recycle and a volume unable to recycle. Assert no permanent fallback. Test no double counting for an ancestor and descendant, hard links and overlap with exact duplicates. Show estimates by category and avoid a combined total for uncertain overlap. Run the tests below and commit.

### C2 · Photo review

**Add** `crates/ffinder-gui/src/similar.rs`. Integrate it through Disk space and reuse the signed-in user's bounded [picture source](../../../../crates/ffinder-app/src/file_actions.rs) and the existing [preview](../../../../crates/ffinder-gui/src/preview.rs) surface. Keep fingerprints session-only. Require the A2 input and B3 isolation reviews. The existing Windows surrogate returns pixels. Verify orientation, coverage, lack of caching and identity before relying on it. If necessary use a constrained decoder or skip unsupported inputs.

- [ ] Author a fixture pack of newly generated or user-owned examples covering a scaled photograph, rotated image, recompressed copy, resized screenshot, similar-but-different documents, flat-color images and a corrupted image. Record expected review pairs and counterexamples. Test `similar::tests::neighbors_do_not_chain_across_a_group` before UI work.
- [ ] Deduplicate reliable file identities and skip unverifiable or online-only files. Request a small orientation-corrected thumbnail. Derive a compact brightness-difference fingerprint and an aspect-ratio check using verified original dimensions. Record the tolerated ratio difference with fixture results. Start with a 9 × 8 grayscale sample and 64 horizontal comparisons. Suppress near-uniform images unless separately reviewed. Compare in stable order with a minimum 0 and maximum 12 differing bits. Tune the suggested setting from measured fixtures. Never present the score as certainty.
- [ ] Freeze a representative per group. Use a deterministic first unassigned image and assign each eligible neighbor only once, comparing to the representative itself. Reset selection whenever scope or grouping changes. Cap candidates at 2,000 and comparisons at 1,999,000. Cache at most 32 thumbnails of 256 × 256 RGBA and discard them on close. A threshold adjustment uses the in-memory scores or recomputes from fingerprints, never rereads originals automatically.
- [ ] Show side-by-side previews, source paths, dimensions when verified and a higher-resolution suggestion. No action may preselect a near match. Confirm a manually selected subset and preserve at least one member. Use C1's reviewed Recycle Bin path. Revalidate identities, modification evidence, availability and membership, including at least one unselected keeper, before each recycle. On any change require new visual review. Never feed these rows to the exact duplicates' automatic selection.
- [ ] Test `similar::tests::distinct_images_start_unmarked`, a hard link, a low-detail screenshot, unsupported decode, missing original, cancellation and repeated slider changes. Report false positives and misses from the fixture set. Disable this view if the decoder or review gate fails. Run tests and commit.

### C3 · Inspect and search archives

**Add** `crates/ffinder-gui/src/archives.rs` for orchestration. Use B3's restricted worker from the first directory parse through integrity testing. Review [the existing ZIP reader](../../../../crates/ffinder-gui/src/preview/documents.rs). Inspect [the current manifest](../../../../crates/ffinder-gui/Cargo.toml) before choosing additional format support. Keep the existing 8 MiB passive preview independent. Never rely on its truncated display strings or a name-keyed reader to enumerate repeated entries.

- [ ] Test `archives::tests::members_never_become_filesystem_paths` with two archives containing the same relative member, a directory record and a repeated name. Identify a row by the verified container identity and member ordinal. Display name alone cannot select a member or authorize an output path.
- [ ] Add **Find member names** over an explicit archive selection or shelf. Support ZIP and compatible JAR listings. Perform literal case-insensitive substring search on decoded relative names, including nested directories. Render controls and direction overrides visibly. Test two containers, Unicode, duplicate names, an unavailable archive and an empty result. Report containing archive, member, size and unsupported status. The only available actions are reveal the container, inspect, test, or request reviewed extraction. No recursive opening or content indexing.
- [ ] Preflight ordinary single-disk ZIP entries using stored or deflate compression. Check offsets, nonoverlap, encodings and length arithmetic before allocation. Compare local and central names, sizes, flags, methods and descriptors. Support one terminal slash on a valid directory only. Reject split, encrypted, ZIP64, ambiguous or malformed structures for extraction. If parser behavior obscures duplicates or boundaries, fail closed. Keep JAR read-only.
- [ ] Bound each raw archive below 4 GiB, central directory at 16 MiB and worker memory at 128 MiB subject to B3 approval. Limit a job to 4,096 entries and 4 GiB expanded across containers, including discarded bytes. Cap raw reads across selected archives as well, at 8 GiB per job. Charge retries and check live progress, memory and elapsed time. Define and test separate approved deadlines for streaming ZIP work before enabling it. An exhausted budget yields incomplete coverage.
- [ ] **Test integrity** streams to a counting sink without writing files. Require complete reads, matching uncompressed sizes and expected checksums. Test corruption late in an entry, lying sizes, excess expansion, unreadable members, truncation and cancellation. Return verified, failed or incomplete with counts. Never claim unsigned data is authentic.
- [ ] Run GUI and app tests, recheck preview limits, then commit. Additional formats are explicit external actions in D2.

### C4 · Create and extract archives

**Change** the C3 archive module and A4 host staging functions. Add `crates/ffinder-app/tests/archive_safety.rs` for isolated filesystem exercises. Reuse B3's constrained worker for untrusted parsing. The worker may stream content, but only the trusted host chooses and publishes filesystem destinations.

- [ ] Test `unsafe_member_rejects_the_entire_write_plan` with rooted names, drive prefixes, UNC, traversal, backslash variants, empty components, streams, reserved names, trailing dots/spaces, case-equivalent outputs, duplicate names, file/directory conflicts, symlinks, links and mismatched headers. Include a valid directory marker as a positive control. Reject a parent swapped after review. Assert the destination is unchanged.
- [ ] For creation, review the complete member map first. Apply the same member-name rules as extraction. Keep shelf order and each root's relative hierarchy, require deliberate aliases on collision and reject an output inside an expanded source tree. Read verified file handles, produce a new private sibling ZIP and verify the exact ordered manifest, sizes, byte content and checksums before no-replace publication. Fail the complete job if a source changes, a size limit would require an unsupported format or the disk fills.
- [ ] For extraction, require a fresh destination below an existing checked local parent. Revalidate the open container and exact ordinals. The host independently validates every selected name and implied directory, then binds each output to its reviewed ordinal. Reject unexpected, missing or repeated streams. Verify actual size and checksum for every selected regular file before publication. Create a private staging tree. Open children relative to verified parents using exclusive creation. Never honor stored links, device types, ACLs, startup behavior or commands. Enforce byte, entry and depth limits independently in the host. Propagate archive origin restrictions to each output or block extraction. Validate the entire staged tree against the manifest and protect it from substitution through one no-replace directory publish.
- [ ] Test `cancel_and_full_disk_do_not_publish`, a concurrent destination creation, a truncated central directory, CRC failure, stale container identity, an unexpected worker frame, origin-marked input and extra files introduced into staging. Verify temporary tree ownership on cleanup. Never recursively remove a path after a substitution. If uncertain, preserve it and expose its location for recovery.
- [ ] Run the local commands. Exercise the public dispatch or worker boundary in integration tests. Keep private host invariants in module tests. Verify a round trip containing Unicode, a comma and repeated base names in distinct folders. Commit and update the archive documentation and limitations.

```text
member record → decode → validate every path component and relative structure
→ check all collisions → user confirms root and members → verified private tree
→ bounded write and integrity check → verify parent and tree → publish once
```

### Commands and exit evidence

```powershell
cargo test -p ffinder-gui --lib
cargo test -p ffinder-app --lib
cargo test -p ffinder-app --test archive_safety
```

The archive integration target is created in C4. Run only the first two commands for C1–C3. Verify with the [local release checks](../2026-12-28-file-tools.md#release-and-safety-gates) and the existing duplicate fixture suite. Record maximum resident thumbnail bytes, partial-results wording, archive limits and exact unsupported formats. Rollback keeps preview, duplicate comparison and original review searches available, hides new writes and retains unresolved recovery records.

## 0.8.0 recorded measurements and limits (2026-12-30)

- **Similar photos thumbnail cap**: 32 cached thumbnails of at most `256 × 256` RGBA = **8 MiB** (`8,388,608` bytes) maximum resident thumbnail pixel data, evicted in favor of grouped members and cleared on close, rescan, or recycle.
- **Partial-results wording**: cleanup reports per-card deduplicated estimates and **Unverified** counts (no combined cross-card total); similar photos label scores as estimates, never certainty; archive search reports incomplete coverage at the 4,096-entry job limit and lists **Showing first 200 of N** when truncated; integrity testing reports **Verified**, **Failed**, or **Incomplete** with counts and states that unsigned checksums do not prove authenticity.
- **Streaming ZIP limits and deadlines (ADR 0016)**: `< 4 GiB` raw archive, `16 MiB` central directory, `4,096` entries/job, `64` nesting depth, `4 GiB` expanded / `8 GiB` raw read budgets/job, `128 MiB` Job Object worker memory, `10 s` CD parse, `30 s`/member, `120 s`/job or creation, `5 s` stall watchdog.
- **Unsupported archive formats**: split/multi-disk ZIP, encrypted ZIP, ZIP64, trailing-data ZIP, non-Stored/Deflate compression methods, ambiguous non-UTF-8 names, symlinks/special entries, header-mismatched/overlapping archives, JAR writes (read-only), `.7z`, `.rar`, `.tar`, and recursive nested archives.
