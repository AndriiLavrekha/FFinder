# C · Cleanup and archives implementation plan

> **For agentic workers:** Follow the [execution sequence and safety gates](../2026-12-28-file-tools.md#how-to-execute-one-task) using `superpowers:subagent-driven-development` or `superpowers:executing-plans` when implementation is authorized.

**Goal** — Help users recover space and collect or extract files without confusing suggestions with proof.

**Architecture** — Extend the existing disk space, duplicate and ZIP preview paths. Use A4 for output safety and the B3 isolation gate for new untrusted decoders.

**Tech stack** — Rust 2024 on Windows x64, MSVC and the existing egui application.

## Global constraints

Apply the [shared constraints](../2026-12-28-file-tools.md#global-constraints) and [tool contracts](../../specs/2026-12-28-file-tools-design.md#contracts-shared-by-the-tools). Paths below are relative to the repository. Tests run on disposable fixtures. New files are proposed. All checks are local.

### C1 · Cleanup suggestions

**Change** [space.rs](../../../../crates/ffinder-gui/src/space.rs), [duplicates.rs](../../../../crates/ffinder-gui/src/duplicates.rs) and [actions.rs](../../../../crates/ffinder-gui/src/actions.rs). Add `crates/ffinder-gui/src/cleanup.rs` and a narrowly scoped shortcut inspector in the Windows host. Reuse 0.7.0's three review searches.

- [ ] Test `cleanup::tests::denied_or_excluded_is_not_empty`. Include an empty folder, a hidden file, a denied listing, a junction, a removable volume, a shortcut to a missing local file and a shortcut to an unavailable share. Only a fully enumerated empty directory can be labelled empty. Do not follow links to decide.
- [ ] Offer separate cleanup cards for empty folders, broken shortcuts, large temporary files, installers, downloads and build directories. Preserve the existing 90-day installer and download and 100 MB temporary-file thresholds as visible proposed defaults. Search build names such as `target`, `bin` and `obj` only within user-selected project roots. Show contextual warnings about repositories, source files and rebuild cost. Do not assume a directory can be recreated.
- [ ] Inspect local shortcut metadata passively, with no resolution prompts, network lookup, execution or icon loading from arbitrary targets. Mark every unknown or unavailable target as unverified. Only a definitive local missing-target result can be a broken shortcut. The selectable file is the shortcut itself.
- [ ] Require explicit per-item selection. Never preselect protected paths, whole drives, the index, cache or recovery area. Recheck current identity, type and eligibility after confirmation. Use the existing Recycle Bin-only path. If current emptiness and a non-recursive removal cannot be guaranteed together, restrict empty folders to review and Reveal. A stale nonempty folder must never be recycled under an empty-folder label.
- [ ] Verify `cleanup::tests::changed_candidate_stays_put` with a file appearing after review. Test no double counting for an ancestor and descendant, hard links and overlap with exact duplicates. Show estimates by category and avoid a combined total for uncertain overlap. Run the tests below and commit.

### C2 · Photo review

**Add** `crates/ffinder-gui/src/similar.rs`. Integrate it through Disk space and reuse the signed-in user's bounded [picture source](../../../../crates/ffinder-app/src/file_actions.rs) and the existing [preview](../../../../crates/ffinder-gui/src/preview.rs) surface. Keep fingerprints session-only. An isolated decoder is a prerequisite for formats the Windows thumbnail path cannot handle safely.

- [ ] Author a fixture pack of newly generated or user-owned examples covering a scaled photograph, rotated image, recompressed copy, resized screenshot, similar-but-different documents, flat-color images and a corrupted image. Record expected review pairs and counterexamples. Test `similar::tests::neighbors_do_not_chain_across_a_group` before UI work.
- [ ] Deduplicate reliable file identities and skip online-only files. Request a small orientation-corrected thumbnail. Derive a compact brightness-difference fingerprint and an aspect-ratio check. Start with a 9 × 8 grayscale sample and 64 horizontal comparisons. Suppress near-uniform images unless separately reviewed. Compare in stable order with a minimum 0 and maximum 12 differing bits. Tune the suggested setting from measured fixtures. Never present the score as certainty.
- [ ] Freeze a representative per group. Compare each proposed member against the representative itself. Cap candidates at 2,000 and comparisons at 1,999,000. Cache at most 32 thumbnails of 256 × 256 RGBA and discard them on close. A threshold adjustment uses the in-memory scores or recomputes from fingerprints, never rereads originals automatically.
- [ ] Show side-by-side previews, source paths, dimensions when verified and a higher-resolution suggestion. No action may preselect a near match. Confirm a manually selected subset and preserve at least one member. Revalidate identities, modification evidence, availability and membership before recycling. On any change require new visual review. Never feed these rows to the exact duplicates' automatic selection.
- [ ] Test `similar::tests::distinct_images_start_unmarked`, a hard link, a low-detail screenshot, unsupported decode, missing original, cancellation and repeated slider changes. Report false positives and misses from the fixture set. Disable this view if the decoder or review gate fails. Run tests and commit.

### C3 · Inspect and search archives

**Add** `crates/ffinder-gui/src/archives.rs` and integrate with [the existing ZIP reader](../../../../crates/ffinder-gui/src/preview/documents.rs). Inspect [the current manifest](../../../../crates/ffinder-gui/Cargo.toml) before choosing additional format support. Keep the existing 8 MiB passive preview independent of explicit larger archive jobs.

- [ ] Test `archives::tests::members_never_become_filesystem_paths` with two archives containing the same relative member, a directory record and a repeated name. Identify a row by the verified container identity and member ordinal. Display name alone cannot select a member or authorize an output path.
- [ ] Add **Find member names** over an explicit archive selection or shelf. Search decoded names after bounded directory inspection. Report containing archive, member, size and unsupported status. The only available actions are reveal the container, inspect, test, or request reviewed extraction. No recursive opening or content indexing.
- [ ] Preflight ordinary ZIP headers, entry count, lengths, encodings, offsets and supported compression methods. Reject encrypted, split and unsupported ZIP64 structures. Bound the raw file to 4 GiB and central directory to 16 MiB. Enforce the design limits again during streaming. Treat headers as untrusted. Keep accumulated directory and name allocations within a recorded memory ceiling.
- [ ] **Test integrity** streams to a counting sink without writing files. Require complete reads, matching uncompressed sizes and expected checksums. Test corruption late in an entry, lying sizes, excess expansion, unreadable members, truncation and cancellation. Return verified, failed or incomplete with counts. Never claim unsigned data is authentic.
- [ ] Run GUI and app tests, recheck preview limits, then commit. Additional formats are explicit external actions in D2.

### C4 · Create and extract archives

**Change** the C3 archive module and A4 host staging functions. Add `crates/ffinder-app/tests/archive_safety.rs` for isolated filesystem exercises. Reuse B3's constrained worker for untrusted parsing. The worker may stream content, but only the trusted host chooses and publishes filesystem destinations.

- [ ] Test `archive_safety::unsafe_member_rejects_the_entire_write_plan` with rooted names, drive prefixes, UNC, traversal, backslash variants, empty components, streams, reserved names, trailing dots/spaces, case-equivalent outputs, duplicate names, file/directory conflicts, symlinks, links and standard directory markers. Reject a parent swapped after review. Assert the destination is unchanged.
- [ ] For creation, review the complete member map first. Keep each root's relative hierarchy, require deliberate aliases on collision and reject an output inside an expanded source tree. Read verified file handles, produce a new private sibling ZIP and test it before no-replace publication. Fail the complete job if a source changes, a size limit would require an unsupported format or the disk fills.
- [ ] For extraction, require a fresh destination below an existing checked local parent. Validate every selected name and every implied directory before creating a private staging tree. Open children relative to verified parents using exclusive creation. Never honor stored links, device types, ACLs, startup behavior or commands. Apply byte, entry and depth limits while streaming. Validate contents and close all files before publishing the directory in one no-replace step.
- [ ] Test `archive_safety::cancel_and_full_disk_do_not_publish`, a concurrent destination creation, a truncated central directory, CRC failure and stale container identity. Verify temporary tree ownership on cleanup. Never recursively remove a path after a substitution. If uncertain, preserve it and expose its location for recovery.
- [ ] Run the local commands. Verify a round trip containing Unicode, a comma and repeated base names in distinct folders. Commit and update the archive documentation and limitations.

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
