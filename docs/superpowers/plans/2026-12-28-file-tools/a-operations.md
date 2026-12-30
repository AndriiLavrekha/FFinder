# A · Safe actions and the file shelf implementation plan

> **For agentic workers:** Follow the [execution sequence and safety gates](../2026-12-28-file-tools.md#how-to-execute-one-task) using `superpowers:executing-plans` when implementation is authorized.

**Goal** — Collect files across tabs, identify blockers, rename and transfer with a reviewed recovery path.

**Architecture** — Reuse the GUI's selection, shell capability and asynchronous requests. Establish local read and storage checks in A2, then require A4 before new filesystem mutations.

**Tech stack** — Rust 2024 on Windows x64, MSVC and the existing egui application.

## Global constraints

Apply the [shared constraints](../2026-12-28-file-tools.md#global-constraints) and [tool contracts](../../specs/2026-12-28-file-tools-design.md#contracts-shared-by-the-tools). Paths below are relative to the repository. Tests run on disposable fixtures. New files are proposed. All checks are local.

## Implementation checkpoint · 29 December 2026

Milestone A is on `release/0.4.0` and pushed as source. An independent review then found recovery, dialog and path defects, fixed in a second commit. No tag, signature or release. The public release stays 0.7.0 and GitHub Actions stays disabled. The platform decision is in [ADR 0014](../../../adr/0014-local-file-tools.md).

Causes of the four earlier failures:

- Staging files were opened with `create_new` but without `write(true)`, which Rust refuses. The collision test had passed without reaching the collision.
- NTFS name tunneling gave a renamed file the creation time of the name it took, so cycles and recovery failed their identity check. The reviewed creation time is now restored after each rename.

Also changed: the Recycle Bin keeps only the shared change lock and protection of FFinder data. The added check had refused hard links, links, cloud files and file systems other than NTFS, which 0.7.0 accepted.

Added later: the Recycle Bin notes each item's volume, file ID and kind when it asks, and refuses the whole batch if any differs just before the shell call. Items without a reliable ID are not compared.

| Local evidence | Result |
| --- | --- |
| `verify-rust.ps1` | Format, Clippy with warnings denied and workspace tests passed: 801 passed, 15 ignored. |
| `test-release-packaging.ps1` and `git diff --check` | Passed. No installation or app launch. |
| Recovery | Swaps and chains interrupted at every step, then finished or restored. Edited, replaced and newly created files covered. 1,000 files renamed in 27 s. |
| Layout | Automated AccessKit checks of Tools, palette, shelf, lock and rename dialogs at 480 × 360 points and scales 1, 1.5 and 2. |

Not performed: physical keyboard, drag and paste, Alt+Tab focus, a second Windows account, ReFS or removable drives, a real full disk, power loss, the ignored tray tests.

### Phase 0 gap-closure update · 30 December 2026

Closed the remaining Milestone A code and automated-test gaps (base `346e766`):

- **A1 scope picker**: opening Tools (`Ctrl+K`) with no selected result never widens to the result list. Compatible actions show an explicit **Choose scope…** picker offering the shelf (respecting the focused shelf scope) or a validated local folder path (for **Copy to…**, rejecting drive roots, traversal, reserved names, trailing spaces/dots, and FFinder data folders).
- **A3 cancel lock lookup**: `FileActions::find_locks` and Restart Manager lookup poll an `AtomicBool` cancellation flag; closing or cancelling ends the Restart Manager session and disables **Refresh** until the previous call returns (tracked across dialog reopen).
- **A6 index exclusions on Copy to**: `ffinder-folder-index` shares `parse_exclusions` with `ipc` and adds `path_matches_exclusions` (single-unit NTFS case folding, verbatim `\\?\` / `\\?\UNC\` handling, prefix-directory matching). Copy review fetches exclusions for covering roots (both ancestor and nested roots), prunes excluded subtrees before descending, shows excluded count and sample, and requires explicit acknowledgement when exclusions cannot be loaded or are custom. Non-Copy recovery records remain byte-identical to v1.
- **A2/A4/A6 adversarial tests**: added junction leaf/parent/ancestor and parent-swap-to-junction tests, denied-open (sharing violation error 32 + `icacls` deny-read error 5 with asserted reset guards), `FILE_ATTRIBUTE_OFFLINE` + `UNSAFE_ATTRIBUTES` check, chunk-2 simulated full-disk copy cleanup, and initial + mid-run `FinalIntent` full-disk recovery preservation tests.
- **Verification & review**: `verify-rust.ps1` passed (`813 passed; 0 failed; 15 ignored` across 86 suites), `test-release-packaging.ps1` (including MSI database validation) and `git diff --check` passed. Independent review found 3 High, 8 Medium, and 9 Low items; all were fixed and re-reviewed (0 Critical/High/Medium remaining). Second-account tests and physical/manual checks remain outstanding.

### A1 · Tools, selection and keyboard routing

**Change** [actions.rs](../../../../crates/ffinder-gui/src/actions.rs), [navigation.rs](../../../../crates/ffinder-gui/src/navigation.rs), [search_view.rs](../../../../crates/ffinder-gui/src/search_view.rs) and [lib.rs](../../../../crates/ffinder-gui/src/lib.rs). Add `crates/ffinder-gui/src/tools.rs` with local tests. Keep `Navigation::filters` and the saved-search dialog mutually exclusive with the palette. The existing `render_tools` already displays those dialogs.

- [ ] In `tools::tests::active_scope_follows_display_order`, select C then A in rows displayed as C, B, A. Require C, A. Change the displayed generation and verify the original scope remains immutable. Use loaded indices with `is_selected`, converting the virtual offset once. Compare the count with `selected_count()`. Reject a marked row evicted by paging, a scanning preview or stale rows shown during a pending search. Test an empty list and a Ctrl-click that removes the highlighted row from a multi-selection.
- [ ] Implement one built-in action list for Tools, palette and row menu. Add a visible keyboard entry in search help. Obtain paths from the current actionable rows via `is_selected`. Do not use the ordering of `selected_paths()`. If selection spans unavailable rows, request a new explicit scope. Never present the loaded page as all hits.
- [ ] Add a labelled Tools section and a searchable palette. Collapse secondary header controls into a new menu on small screens. In `render_frame` route keys once before preview, search input, tabs and results. The top modal owns keys and clicks. Enable Ctrl+K from ordinary search and results. F2 is available only in the focused result list or shelf after A5. Use existing handlers for copy, reveal, preview and Disk space. Open a separate pin prompt before persisting a bookmark. No palette action applies a write directly.
- [ ] In `tools::tests::palette_consumes_keys_once`, simulate opening, navigating and dismissing the palette with a pending preview, a focused editor and a Recycle Bin question. Verify a safe return to focus and no accidental delete, open or double dispatch. Cover Escape and Enter in the closing frame and a right-click on an unselected row. Verify one dispatch, return focus and scroll, descriptive disabled reasons, and the same actions from menu and keyboard. Run the existing AccessKit harness at 480 × 360 points and all design scales.
- [ ] Run the GUI tests below and commit the shared entry points before extending them.

```text
resolve(action, current window) → unavailable(reason) | choose scope | freeze(rows, generation)
activate(frozen) → existing action | open review | start explicitly requested read
complete(job id) → update its owner only if the id still matches
```

### A2 · Session shelf and saved collections

**Change** the A1 GUI modules, add `crates/ffinder-gui/src/shelf.rs` and extend [user-profile](../../../../crates/user-profile/src/lib.rs) with a sibling `collections.rs` codec. Read [layout_save.rs](../../../../crates/ffinder-gui/src/layout_save.rs) and [trends.rs](../../../../crates/ffinder-gui/src/trends.rs) for existing stable-lock and local-path practices. Keep the new record format separate from the settings file.

- [ ] Test `shelf::tests::shelf_survives_tab_changes_without_touching_files`. Add A and B in one tab, B and C in another, reorder C before A, remove B, clear, then assert all three files and the clipboard are unchanged.
- [ ] After A2's ADR, add a safe host capability in `file_actions.rs` for live local inspection and checked reads, shared with A3 and later tools. Implement the [read boundary](../../specs/2026-12-28-file-tools-design.md#read-boundaries) on a worker. Test a junction swap, excluded descendant, replaced object, denied open, hard links and a placeholder without hydration. Keep platform details private to the host.
- [ ] A shelf entry holds the exact path, display name, kind and observed identity when available. Resolve live state asynchronously. Preserve distinct case-sensitive names and hard links. Flag changed or missing items. Require explicit reattachment when an original cannot be verified. Route drag to the existing timer-based UI method and copy to the existing clipboard methods after validation. Support drag of the full shelf in shelf order. Test denial without silent omission and preserve copy/link effects only.
- [ ] Persist only on explicit save. Use an owned local `collections` file with format version, revision, collection ID, unique display name and ordered records. Encode path lengths with bounds checked before allocation. Include an explicit identity-absent marker. Never use a display name as a disk filename. Support open as a copy, rename, delete and clear. Guard replacement by a store instance ID and monotonically increasing revision under a stable lock. Clear leaves an empty revised catalog to invalidate stale writers. Recreating a missing file requires a fresh save and new instance ID. On conflict, show reload or save as a new collection.
- [ ] Test `collections::tests::stale_save_never_revives_a_removed_collection`, unknown versions, quota boundaries, corrupt lengths, local path rejection and a locked file. Test parent redirection, links at the lock or data path, concurrent clear and a stale writer after recreation. Use the trusted default directory, restrict access to the owner and verify every open. Treat `trends.rs` as a pattern only. Path checks ahead of a later open do not prevent substitution. Keep I/O and lock waits off the UI thread. Failed writes preserve previous bytes. Version 0.7.0 must still open the existing profile.
- [ ] Run GUI and profile tests. Confirm the shelf works without a writable profile. Commit. Copy-to and Move-to are enabled by A6, ZIP by C4.

### A3 · Lock lookup

**Change** [Windows file actions](../../../../crates/ffinder-app/src/file_actions.rs) and the existing safe GUI file-action boundary. Add `crates/ffinder-app/src/locks.rs` for the private adapter and `crates/ffinder-gui/src/locks.rs` for presentation. Check the Windows bindings in `crates/ffinder-app/Cargo.toml` before enabling the minimum required feature.

- [ ] Test `locks::tests::unknown_is_not_unlocked` with simulated zero, denied, disappearing and growing result lists. A stale PID must never activate a different window. The absence of a shell capability disables the action.
- [ ] On a worker accept one checked local regular file and recheck identity after lookup. Distinguish directories, inaccessible targets and remote paths. Use a short-lived Windows [Restart Manager session](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmstartsession). [Register the file](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmregisterresources), [query the list](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmgetlist) and [end the session](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmendsession) on every successful session start, including failure and cancellation paths. Bound list resizing to three retries and 256 records, reporting overflow as incomplete.
- [ ] Return observed app metadata, PID, start time, available service labels and observation time. Suppress details outside the caller's permitted session. Include Refresh and explain zero results. For activation recheck the PID, start time, visible window ownership and current interactive session. A denied activation is a normal outcome. No termination, elevation, shutdown or background polling.
- [ ] Test an isolated fixture held open by a cooperating test child. Verify cleanup on cancellation and refresh after release, accepting that Windows can omit a holder. A retry returns to A5/A6 preflight. Run the app and GUI tests and commit.

### A4 · Destination safety and recovery records

**Add** `crates/ffinder-app/src/file_actions/changes.rs` for handle-based operations and `crates/ffinder-gui/src/change_plan.rs` for preview. Keep the record codec with its owner in `crates/ffinder-app/src/file_actions/recovery.rs`. Extend existing `FileActions` only with safe data and implement the test fakes. Amend [ADR 0012](../../../adr/0012-file-actions-boundary.md) before enabling writes.

- [ ] Begin with `changes::tests::occupied_destination_is_never_replaced`. Introduce a conflicting file between review and execution. Assert both inputs and the intruding output retain their original bytes. Also test a renamed parent, junction substitution, hard link, invalid names, inaccessible parent and missing identity.
- [ ] Freeze a reviewed batch with an immutable ID, ordered source and destination pairs, expected file and parent identities and preflight results. Reject trailing dots/spaces, case-equivalent outputs, reserved device names even with extensions, stream syntax, absolute replacement names and normalization escapes. Make filesystem checks authoritative even when string checks pass.
- [ ] Use local, non-reparse source and destination directories under the current user. For every path component validate the open handle and hold directory handles against redirection during use. Bind rename to the validated source handle. Use no-replace operations even for temporary files. Refuse unsupported filesystems or unverifiable directories. Never downgrade to check-then-overwrite. Keep FFinder’s own settings, index, locks, recovery and temporary work areas out of user operations. Reject alternate names for those objects. Use checked arithmetic and component, full path and journal size limits before allocation.
- [ ] Implement the [write protocol](../../specs/2026-12-28-file-tools-design.md#write-protocol) as a small typed state machine. Obtain the per-account mutation lock before checking pending recovery, retain it through execution and final recording. Reject a second writer rather than queueing an obsolete confirmation. Integrate the same lock into existing recycle and duplicate actions, rechecking after confirmation. Use stable non-replaced lock files, consistent lock order and bounded waits. Hold no locks while awaiting FFinder confirmation. Validate the entire batch after locking and each operation again immediately before use.
- [ ] In `recovery::tests::interrupt_after_each_transition`, stop between each write intent, filesystem step and recorded outcome. Reopen the job from disk, including the case where the rename succeeded before its completion marker. Require identity-based reconciliation and a user choice. Write a bounded versioned record with job and step IDs, flush and atomically replace it. A failed intent write forbids the step. A failed outcome write stops subsequent steps. Test torn, newer and forged records, ambiguous aliases, a missing stage, a second interruption during restore and exhausted disk. Preserve evidence and block overlapping writes. A corrupt record cannot authorize deletion or automatic replay. Preflight the worst-case record size. Keep the prior undo and pending record separately. Transfer to undo before clearing pending, deduplicating by job ID across a crash. For an interrupted inverse reconcile the consumed undo ID before clearing pending. A move has recovery only. Corrupt or irreconcilable state needs an explicit export and acknowledge option that leaves user files untouched.
- [ ] Test `changes::tests::active_change_defers_exit_and_update` in [tray_app.rs](../../../../crates/ffinder-app/src/tray_app.rs), [updates.rs](../../../../crates/ffinder-gui/src/updates.rs) and standalone close handling. Hiding can continue work. Intercept exit before shutdown and automatic or manual update before launching the installer, including when a second window owns the mutation lock. Preserve pending recovery through forced termination. Surface pending work on startup and before new writes. Keep ordinary search available.
- [ ] Verify on a temporary same-volume tree and in two processes with the same account. Include an Explorer-launched window and a different account unable to read the record. Test reacquisition after a crashed writer. Run app and GUI tests and commit.

```text
preview → confirmed → locked → validated → durable intent
for each transition: record intent → perform without replacement → record observed result
cancel or failure → stop issuing changes → reconcile → report or offer recovery
success → retain undo for a rename or consume it on undo → clear pending → unlock → refresh
```

### A5 · Rename and undo

**Add** `crates/ffinder-gui/src/rename.rs`. Call A4 for preflight, commit and inverse actions. Review the existing bounded regex behavior in [the query parser](../../../../crates/query-engine/src/lib.rs) before adding a direct dependency for substitutions. Keep replacement syntax independent of the query language.

- [ ] In `rename::tests::preview_is_the_execution_plan`, exercise stem-only replacement, regex captures, case, trimming, character removal, prefix, suffix, ordered counters and local dates. Include `.env`, `archive.tar.gz`, a skipped item, invalid dates, multi-byte names and two names that converge. Use a 128-byte pattern limit, bounded compilation and replacement counts, and checked padding, counters and output lengths. Reject unknown captures even when no file matches. Test creation and modification dates, zero-width matches, overflow, Unicode case expansion and an invalid resulting name.
- [ ] Build a live original → final table with a fixed input order and explicit extension toggle. A single leading dot is part of the stem. Freeze timestamps, widths and values for the displayed plan. A modification to a rule, row inclusion, order or destination invalidates prior consent. Never recurse into a selected directory from F2.
- [ ] In `rename::tests::case_change_swap_and_cycle_recover`, test A→B, B→A, a three-way cycle and case-only rename. Stage every changing member of the conflicting set to unique sibling names first, then finalize. Reject hard-link ambiguity in changing sets. Treat skipped members as occupied outputs and recheck dependent conflicts until the ready set is stable. A skipped row keeps its number. Test A→B→C when C is occupied and a participant is skipped. Stop on any failure. A4 offers an inverse plan only when original places are free or occupied by another verified participant in that inverse.
- [ ] Present a result row per file. Refresh successful paths and verified active shelf references as one map, including swaps. Saved collections remain snapshots. Include a lock lookup action on sharing violations. Verify a same-name replacement after the confirmation prevents both forward and inverse actions. Test undo after relaunch with changed metadata, an occupied old name and an interrupted inverse. Consume undo only after a fully verified inverse.
- [ ] Run local app and GUI tests and commit. Record the observed names after each failure injection.

### A6 · Copy to, move to and retries

**Change** A2 shelf, A4 change plan, recovery and host files. Reuse the same confirmation flow in B4 and C4.

- [ ] Test `changes::tests::copy_never_leaves_a_partial_final_file` with a full disk simulation, cancellation, stale source, occupied output and destination changed after staging. Require untouched originals and a specific reason. Test descendant destination rejection and overlapping selections.
- [ ] For folder copy, build an explicit ordered manifest of files and required directories, including empty ones, root aliases, conflicts, exclusions and estimated bytes. Create missing directories exclusively under checked parents. Reopen existing directories only when reviewed by identity. No implicit merges or overwrites. Test conflicting roots, a late child, and cancellation after creating a directory. Keep completed results and report any newly created directories.
- [ ] Copy verified input bytes to exclusive staging. Detect changes during the read. Compare the staged file byte by byte against the stable source and prevent substitution through publication. Define the copy's metadata policy before confirmation. Preserve origin security markings and reject unsupported streams, encryption or other cases that risk silent loss. Report orphan cleanup failures.
- [ ] Use A4 for same-volume moves of individual regular files with recovery. Offer a separate copy on a volume boundary. Do not turn a copy into an implicit deletion. For a cross-volume transfer the user must review any original cleanup independently. Explain why a folder can be copied but cannot be moved as a tree in this slice. Verify the source survives a cross-volume copy.
- [ ] A failed row can be retried only by creating a new preview from current inputs. Exercise partial success, cancellation, collisions, two windows and recovery on relaunch. Check that clearing a saved collection cannot remove copied outputs. Run tests and commit.

### Commands and exit evidence

```powershell
cargo test -p ffinder-user-profile
cargo test -p ffinder-gui --lib
cargo test -p ffinder-app --lib
cargo test -p ffinder-app --test role_dispatch
```

Expect the new tests and existing selection, startup, recycling and shortcut tests to pass. Use the [common verification sequence](../2026-12-28-file-tools.md#release-and-safety-gates). In a disposable account verify keyboard-only operation, actual drag/copy, Alt+Tab focus, Cancel, crash recovery and undo. If mutations cannot pass, keep their controls disabled while the read-only shelf and lock lookup remain usable. Test reopening with the same compatible reader before any downgrade. Warn while a batch is unresolved.
