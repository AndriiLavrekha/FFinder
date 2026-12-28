# A · Safe actions and the file shelf implementation plan

> **For agentic workers:** Follow the [execution sequence and safety gates](../2026-12-28-file-tools.md#how-to-execute-one-task) using `superpowers:subagent-driven-development` or `superpowers:executing-plans` when implementation is authorized.

**Goal** — Collect files across tabs, identify blockers, rename and transfer with a reviewed recovery path.

**Architecture** — Reuse the GUI's selection, shell capability and asynchronous requests. Introduce the Windows mutation boundary only when the first real write needs it.

**Tech stack** — Rust 2024 on Windows x64, MSVC and the existing egui application.

## Global constraints

Apply the [shared constraints](../2026-12-28-file-tools.md#global-constraints) and [tool contracts](../../specs/2026-12-28-file-tools-design.md#contracts-shared-by-the-tools). Paths below are relative to the repository. Tests run on disposable fixtures. New files are proposed. All checks are local.

### A1 · Tools, selection and keyboard routing

**Change** [actions.rs](../../../../crates/ffinder-gui/src/actions.rs), [navigation.rs](../../../../crates/ffinder-gui/src/navigation.rs), [search_view.rs](../../../../crates/ffinder-gui/src/search_view.rs) and [lib.rs](../../../../crates/ffinder-gui/src/lib.rs). Add `crates/ffinder-gui/src/tools.rs` with local tests. Keep `Navigation::filters` and the saved-search dialog mutually exclusive with the palette. The existing `render_tools` already displays those dialogs.

- [ ] In `tools::tests::active_scope_follows_display_order`, select C then A in rows displayed as C, B, A. Require C, A. Change the displayed generation and verify the original scope remains immutable. Cover the virtual file list, an empty table and stale rows still drawn during a pending search.
- [ ] Implement one built-in action list for Tools, palette and row menu. Add a visible keyboard entry in search help. Obtain paths from the current actionable rows via `is_selected`. Do not use the ordering of `selected_paths()`. If selection spans unavailable rows, request a new explicit scope. Never present the loaded page as all hits.
- [ ] Bind Ctrl+K and F2 with focus guards. Disable unsupported actions with a reason. Keep the command list useful on day one by routing existing copy, reveal, pin, preview and disk-space actions through the current handlers. Register future commands as their tasks land.
- [ ] In `tools::tests::palette_consumes_keys_once`, simulate opening, navigating and dismissing the palette with a pending preview, a focused editor and a Recycle Bin question. Verify a safe return to focus and no accidental delete, open or double dispatch. Test the narrowest layout using the existing AccessKit qualification harness.
- [ ] Run the GUI tests below and commit the shared entry points before extending them.

```text
resolve(action, current window) → unavailable(reason) | choose scope | freeze(rows, generation)
activate(frozen) → existing action | open review | start explicitly requested read
complete(job id) → update its owner only if the id still matches
```

### A2 · Session shelf and saved collections

**Change** the A1 GUI modules, add `crates/ffinder-gui/src/shelf.rs` and extend [user-profile](../../../../crates/user-profile/src/lib.rs) with a sibling `collections.rs` codec. Read [layout_save.rs](../../../../crates/ffinder-gui/src/layout_save.rs) and [trends.rs](../../../../crates/ffinder-gui/src/trends.rs) for existing stable-lock and local-path practices. Keep the new record format separate from the settings file.

- [ ] Test `shelf::tests::shelf_survives_tab_changes_without_touching_files`. Add A and B in one tab, B and C in another, reorder C before A, remove B, clear, then assert all three files and the clipboard are unchanged.
- [ ] A shelf entry holds the exact path, display name, kind and optional observed identity. Preserve distinct case-sensitive entries. Resolve current availability on a worker and never replace the path with a file of the same name elsewhere. Route drag to the existing drag method and copy to the existing clipboard methods. Mark missing items and ask before reattachment.
- [ ] Persist only on explicit save. Use an owned local `collections` file with format version, revision, collection ID, unique display name and ordered records. Encode path lengths with bounds checked before allocation. Include an explicit identity-absent marker. Never use a display name as a disk filename. Support open as a copy, rename, delete and clear. Guard replacement by an expected revision under the stable lock. On conflict, show reload or save as a new collection.
- [ ] Test `collections::tests::stale_save_never_revives_a_removed_collection`, unknown versions, quota boundaries, corrupt lengths, local path rejection and a locked file. Failed writes preserve previous bytes. Version 0.7.0 must still open the existing profile.
- [ ] Run GUI and profile tests. Confirm the shelf works without a writable profile. Commit. Copy-to and Move-to are enabled by A6, ZIP by C4.

### A3 · Lock lookup

**Change** [Windows file actions](../../../../crates/ffinder-app/src/file_actions.rs) and the existing safe GUI file-action boundary. Add `crates/ffinder-app/src/locks.rs` for the private adapter and `crates/ffinder-gui/src/locks.rs` for presentation. Check the Windows bindings in `crates/ffinder-app/Cargo.toml` before enabling the minimum required feature.

- [ ] Test `locks::tests::unknown_is_not_unlocked` with simulated zero, denied, disappearing and growing result lists. A stale PID must never activate a different window. The absence of a shell capability disables the action.
- [ ] Accept one checked local file. Use a short-lived Windows [Restart Manager session](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmstartsession). [Register the file](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmregisterresources), [query the list](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmgetlist) and [end the session](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmendsession) on every path. Bound list resizing to three retries and 256 records, reporting overflow as incomplete.
- [ ] Return observed app metadata, PID, start time and observation time. For activation recheck the PID, start time, visible window ownership and current interactive session. A denied activation is a normal outcome. No termination, elevation, shutdown or background polling.
- [ ] Test an isolated fixture held open by a cooperating test child. Verify cleanup on cancellation and refresh after release, accepting that Windows can omit a holder. A retry returns to A5/A6 preflight. Run the app and GUI tests and commit.

### A4 · Destination safety and recovery records

**Add** `crates/ffinder-app/src/file_actions/changes.rs` for handle-based operations and `crates/ffinder-gui/src/change_plan.rs` for preview. Keep the record codec with its owner in `crates/ffinder-app/src/file_actions/recovery.rs`. Extend existing `FileActions` only with safe data and implement the test fakes. Amend [ADR 0012](../../../adr/0012-file-actions-boundary.md) before enabling writes.

- [ ] Begin with `changes::tests::occupied_destination_is_never_replaced`. Introduce a conflicting file between review and execution. Assert both inputs and the intruding output retain their original bytes. Also test a renamed parent, junction substitution, hard link, invalid names, inaccessible parent and missing identity.
- [ ] Freeze a reviewed batch with an immutable ID, ordered source and destination pairs, expected file and parent identities and preflight results. Reject trailing dots/spaces, case-equivalent outputs, reserved device names even with extensions, stream syntax, absolute replacement names and normalization escapes. Make filesystem checks authoritative even when string checks pass.
- [ ] Use local, non-reparse source and destination directories under the current user. For every path component validate the open handle and hold directory handles against redirection during use. Bind rename to the validated source handle. Use no-replace operations even for temporary files. Refuse unsupported filesystems or unverifiable directories. Never downgrade to check-then-overwrite.
- [ ] Implement the [write protocol](../../specs/2026-12-28-file-tools-design.md#write-protocol) as a small typed state machine. Obtain the per-account mutation lock before checking pending recovery, retain it through execution and final recording. Reject a second writer rather than queueing an obsolete confirmation. Hold no settings lock while waiting for the user.
- [ ] In `recovery::tests::interrupt_after_each_transition`, stop between each write intent, filesystem step and recorded outcome. Reopen the job from disk, including the case where the rename succeeded before its completion marker. Require identity-based reconciliation and a user choice. Corrupt records cannot authorize writes. Do not start a batch that cannot fit a worst-case completion record.
- [ ] Verify on a temporary same-volume tree and two simulated windows. Keep existing application functions available even if recovery is blocked. Run app and GUI tests and commit.

```text
preview → confirmed → locked → validated → durable intent
for each transition: record intent → perform without replacement → record observed result
cancel or failure → stop issuing changes → reconcile → report or offer recovery
success → retain inverse for last reversible batch → release lock → refresh
```

### A5 · Rename and undo

**Add** `crates/ffinder-gui/src/rename.rs`. Call A4 for preflight, commit and inverse actions. Review the existing bounded regex behavior in [the query parser](../../../../crates/query-engine/src/lib.rs) before adding a direct dependency for substitutions. Keep replacement syntax independent of the query language.

- [ ] In `rename::tests::preview_is_the_execution_plan`, exercise stem-only replacement, regex captures, case, trimming, character removal, prefix, suffix, ordered counters and local dates. Include `.env`, `archive.tar.gz`, a skipped item, invalid dates, multi-byte names and two names that converge. Limit patterns to 128 bytes, bound expansion and reject unknown captures.
- [ ] Build a live original → final table with a fixed input order and explicit extension toggle. A single leading dot is part of the stem. Freeze timestamps, widths and values for the displayed plan. A modification to a rule, row inclusion, order or destination invalidates prior consent. Never recurse into a selected directory from F2.
- [ ] In `rename::tests::case_change_swap_and_cycle_recover`, test A→B, B→A, a three-way cycle and case-only rename. Stage every changing member of the conflicting set to unique sibling names first, then finalize. Treat skipped members as occupied outputs. Stop on any failure. A4 offers an inverse plan only when original places are free or occupied by another verified participant in that inverse.
- [ ] Present a result row per file. Refresh only successful paths and available collection bindings. Include a lock lookup action on sharing violations. Verify a same-name replacement after the confirmation prevents both forward and inverse actions. An interrupted inverse is itself recoverable.
- [ ] Run local app and GUI tests and commit. Record the observed names after each failure injection.

### A6 · Copy to, move to and retries

**Change** A2 shelf, A4 change plan, recovery and host files. Reuse the same confirmation flow in B4 and C4.

- [ ] Test `changes::tests::copy_never_leaves_a_partial_final_file` with a full disk simulation, cancellation, stale source, occupied output and destination changed after staging. Require untouched originals and a specific reason. Test descendant destination rejection and overlapping selections.
- [ ] Allow explicit destinations, preserve relative structure, show estimated bytes and review the exact expanded file list. Check source identity and size/time before and after a streamed copy. Verify the closed staged output against the source before final publication. Keep the temporary private to the operation and report orphan cleanup failures.
- [ ] Use A4 for same-volume moves with recovery. Offer a separate copy on a volume boundary. Do not turn a copy into an implicit deletion. For a cross-volume transfer the user must review any original cleanup independently. Rename and move do not silently modify an unreviewed subtree.
- [ ] A failed row can be retried only by creating a new preview from current inputs. Exercise partial success, cancellation, collisions, two windows and recovery on relaunch. Check that clearing a saved collection cannot remove copied outputs. Run tests and commit.

### Commands and exit evidence

```powershell
cargo test -p ffinder-user-profile
cargo test -p ffinder-gui --lib
cargo test -p ffinder-app --lib
cargo test -p ffinder-app --test role_dispatch
```

Expect the new tests and existing selection, startup, recycling and shortcut tests to pass. Use the [common verification sequence](../2026-12-28-file-tools.md#release-and-safety-gates). In a disposable account verify keyboard-only operation, actual drag/copy, Alt+Tab focus, Cancel, crash recovery and undo. If mutations cannot pass, keep their controls disabled while the read-only shelf and lock lookup remain usable. Never remove the recovery reader on downgrade while a batch is unresolved.
