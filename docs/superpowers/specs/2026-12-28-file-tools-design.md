# FFinder file tools design

**Reviewed proposal, 28 December 2026.** This is a proposed expansion of [0.7.0](../../0.7.0.md). The [implementation plan](../plans/2026-12-28-file-tools.md) maps each behavior to code, tests and a release decision. See the [independent review](../plans/2026-12-28-file-tools/review.md) for what still needs proof. Milestones indicate order only.

## What changes for a user

A designer searches for client images, adds three to a shelf, finds two more in another tab, then selects the five in order. **F2** previews names like `Portfolio-001.jpg`. One photo is locked. The user sees the affected row, checks which app is using it and retries. Later they can turn that same shelf into a ZIP or convert it to another image format. Clearing the shelf leaves the originals untouched.

A developer selects two project folders, compares them and copies only the missing files into a chosen destination. To find a configuration key, they narrow the search to `ext:toml within:"D:/Work"`, add `content:"timeout"`, then explicitly start a scan. A snippet opens at the matching line. Closing the scan discards the snippets.

### Why these tools share a window

| Approach | Benefit | Cost | Decision |
| --- | --- | --- | --- |
| Add separate utility windows and independent file lists | Fast prototypes | Repeat selection, history, safety and progress behavior | Reject |
| Forward every operation to installed utilities | Small core | Setup burden, inconsistent cancellation and data handling | Use only for specialized formats and optional comparison |
| Share selection, preflight and outcome reporting in FFinder | Reuse current results and file actions, consistent keyboard behavior | Requires careful separation between search and slow work | **Choose this** |

Build original behaviors and copy. External utilities are references or explicitly chosen local applications. Do not copy their interfaces, assets, private formats or implementation. No bundled helper or new license is approved by this design.

## Interaction model

Keep the existing search header and type filters. Add a single **Tools** entry. In narrow layouts group secondary actions in a new labelled menu. The full catalog is reachable without a selection. **Ctrl+K** opens a searchable palette in the active window. A result context menu uses the same actions. Empty selections show scope pickers. A disabled action explains what is missing. **F2** opens rename only from a focused result list or shelf. No new system-wide shortcut.

```text
[Tabs]              Client work    Reference                         [+]
[Search]            ext:jpg within:"D:/Client"             [Tools] [⚙]
[Current results]   2 selected                             [Add to shelf]
                    …                                     [Shelf · 5]

Ctrl+K              Find an action…
                    Compare files           2 selected
                    Add to shelf            2 selected
                    Rename…                 Preview required
                    What's using this?      Select one file

Rename              5 files · Shelf order · Start at 001
                    Before                After                 State
                    sketch.jpg            Portfolio-001.jpg     Ready
                    final.jpg             Portfolio-002.jpg     In use
                    [Back]                          [Review 4 ready files]
```

The example shows the **Review** step. The final confirmation lists the exact ready set, skipped reasons and destination. Changed inputs invalidate that confirmation. Preserve the search and scroll position when returning from a tool. Keep focus on the initiating control or a safe fallback. Arrow keys move within the palette, Enter opens a tool and Escape dismisses the top layer. The palette never activates a write directly. Give Cancel initial focus in confirmations. An editor, preview or confirmation consumes its own keys before result shortcuts. Never send a background Delete, Space or Enter. Communicate progress, disabled states and conflicts through text and accessible names as well as color. Test at 480 × 360 points and 100%, 150% and 200% scale.

### Scope and lifetime

- Show the source and item count at all times. A command receives **Selected**, **Shelf**, **Current query** or **Chosen folder**. No silent widening from a selected subset to every hit. No implicit traversal of an entire drive. For collection jobs show the scan root, whether descendants are included, limits and possible omissions before starting.
- An explicit selection freezes the visible paths in displayed order. Existing multi-selection stores a sorted set of paths. Reconstruct the display order from selected rows, never from that set's iteration order. Preserve order when collecting successive selections. A path is a reference. Storage, display and current permission are different things.
- For **Current query**, start at offset zero and freeze the original expression, root and exclusion rules, sort, date predicates and preferred paths. Follow the [two IPC paging contracts](../plans/2026-12-28-file-tools/b-search.md). Discard inconsistent results. Preview, limited or interrupted lists cannot authorize a whole-query write. IPC 9 supplies a generation on each reply but cannot pin a snapshot across a service restart. Describe coverage as indexed candidates. Never infer disk completeness or use a corrected query without consent.
- Each window owns one foreground job. Bind it to a unique job and origin tab ID. Selection jobs continue across tab changes. A query edit or closure of its tab cancels its pending scan. Late messages cannot repopulate another tool. Retain the terminal report of an active write even if its tab closes. No automatic resume at sign-in, service reconnect or profile load. Hiding to tray can continue an explicit job. Before exit offer wait or safe stop. Defer update installation while work or unresolved recovery prevents safe exit.
- Ordinary queries continue to use [the compact index](../../adr/0010-compact-in-memory-index.md). The file index and per-user background service get no new content, tag, conversion or write authority. All operations run as the signed-in user. No new service, elevation, network listener, telemetry, account or plug-in loader.

## Ten tools

### T1 · Bulk rename

Start with local files. Support literal and bounded regular-expression replacement, case conversion, trimming, removal of characters, prefixes, suffixes, numbering with start and padding, and creation or modification dates. Apply rules in the displayed order to the stem. Preserve the last extension unless explicitly included. Show non-ASCII and dotfile examples. Freeze local date values and ordering at preview time. A skipped row keeps its sequence number. Invalid patterns and missing capture groups stop preview with an inline error.

Preview original and final names, directory, conflicts and unchanged rows. A result is one filename, never a path. Reject reserved names, streams, control characters, empty components, trailing dots/spaces, separators and destination collisions. A missing, locked or changed file never gets silently substituted. Recompute the ready set after each exclusion. A skipped source still occupies its name. Handle swaps, longer cycles and case-only changes via recoverable staging. Support **Undo last rename** only after a fresh inverse preview with the same checks. Explain partial completion and remaining temporary names. See the [write protocol](#write-protocol).

### T2 · Search file contents

Add a **Search contents** action and GUI-only positive `content:"phrase"` terms that combine with metadata filters. Example: `content:"invoice number" ext:pdf,txt`. The user chooses a scope, sees the candidate count and clicks **Search contents**. Live typing, opening a smart folder, loading history and previews never start a content scan. Text search is literal, case-insensitive by default with a case toggle. Show matched lines with highlighted text, file path and line number where available. Open a bounded preview around that line. A document hit names the extracted part instead of inventing a page number.

Stream plain UTF-8 and BOM-marked UTF-16 text with boundary-safe matching. Use an isolated, bounded extractor for supported PDF and office text. Reuse the [document preview limits](../../adr/0013-reading-file-contents-on-request.md) and report excerpt coverage visibly. A preview is not proof of a whole document miss. Show unreadable, binary, encrypted, too large, offline, changed and partial counts separately. No persistent content index, stored snippets or automatic query history. Keep matching in the interactive client. A document worker receives only approved input and returns bounded text with coverage.

### T3 · File shelf

**Add to shelf** collects references across searches and tabs. Display order, source folder, item state and count. Reorder, remove, retry missing items, drag out, copy files or paths, copy to a destination, move, rename, compress, compare and convert compatible items. Clear removes references only. Identical paths coalesce. Two hard-link names remain distinguishable. Block duplicate operations on the same underlying file unless the operation explicitly supports aliases.

Default to one in-memory shelf per window. **Save collection** names a local snapshot after explaining that paths will be retained. Reopen, rename or delete saved collections without changing referenced files. Show stale, offline and replaced references. A replacement or a saved path lacking reliable identity needs explicit reattachment. A verified FFinder rename or move follows the active shelf. A saved collection remains a snapshot until deliberately updated. Folder descendants enter only when the chosen operation supports recursion and the user reviews the expanded scope. Drag offers copy or link only. Move applies to same-volume files. Copy can also expand folders, subject to review. A mixed shelf can keep unsupported items while the review identifies the subset that will be acted on.

### T4 · Compare files and folders

Exactly two files or two folders. Label left and right explicitly and provide **Swap sides**. For text show bounded side-by-side line differences and changed line counts. For binary files offer byte comparison. Folder comparison uses relative paths and displays only-left, only-right, different, same metadata, verified equal and unknown. Compare size and modified time first. Only a successful byte check can mark files verified equal. A stale, excluded, denied or interrupted subtree is unknown. A filtered index cannot prove absence. Confirm current existence from disk before any copy.

Offer **Copy selected →** and **← Copy selected** for missing files. For a changed file with an existing target, preview a new name beside it or skip. Unknown and equal pairs are ineligible. Offer a UTF-8 report export with relative paths, status, scope and omissions, with a privacy warning. Optional handoff to a user-selected comparison viewer requires two explicit files. No mirroring, propagation of deletions, background sync or silent overwrite.

### T5 · What's using this file?

One local regular file at a time. Show permitted application names, process IDs and available service labels, the observation time and **Refresh**. Offer **Switch to window** only for a verified current-session application with an eligible window. A closed or reused process ID requires a refresh. Return to the failed operation's review screen to retry. Never kill a process, close handles, request shutdown or elevate. Empty and unavailable results must not promise a file is unlocked. Directories, remote paths and access failures receive distinct explanations.

### T6 · Similar photos and cleanup

Extend Disk space with separate **Exact duplicates**, **Similar photos** and **Review cleanup** views. Keep exact byte comparison and [duplicate revalidation](../../adr/0013-reading-file-contents-on-request.md). On request, compare local images using bounded thumbnails, orientation normalization and a visual fingerprint. Group by similarity to a displayed representative, show a threshold slider, dimensions when known, side-by-side inspection and a suggested keeper. Avoid grouping distant images just because each resembles a third. Quality suggestions never preselect deletion. Include resized photos and screenshot variants.

Offer empty folders, broken shortcuts, old installers, forgotten downloads, large temporary files and build caches as distinct rules. Reuse existing review queries. Age or a name like `target` is a hint, never permission to delete. Show empty folders and build directories for inspection and Reveal. Never pass directory trees to a cleanup deletion. Unreadable folders, links and offline destinations are unknown. Inspect shortcuts without execution or remote resolution. Program directories and build trees require an explicit scope. Never auto-select all near matches. Show estimated logical bytes separately from actual free space. For eligible files reuse the Recycle Bin confirmation, repeat verification and disclose the remaining path race in [ADR 0013](../../adr/0013-reading-file-contents-on-request.md). Never fall back to permanent deletion.

### T7 · Archives

Create a ZIP from results, a shelf or an explicitly expanded folder. Preview member names, duplicate names and total source size. Preserve structure below chosen roots. Require explicit root aliases for collisions. Offer **List**, **Find member names**, **Test integrity** and **Extract selected**. Show hits as a container path plus a separate member name. A member can never become an OS path by concatenating display text.

Start with normal ZIP files and compatible JAR listings. Test integrity by reading members to completion and validating recorded sizes and checksums, subject to resource limits. A skipped member means partial verification. A successful check is not an authenticity guarantee. For 7z, RAR or other formats offer an optional handoff to a supported installed archive manager. Label the handoff and do not claim native search or extraction for unsupported formats.

### T8 · Convert files

Select compatible files and choose a preset, destination and naming rule. Show a sample of final names, provider, quality and metadata policy before starting. The delivery matrix covers PNG to JPEG/WebP, JPEG to PNG/WebP, HEIC to JPEG, WAV to MP3/FLAC, MKV to MP4 and an ordered image selection to one PDF. A provider must prove the preset is available. If absent or unsupported, explain which component is missing and keep the original selection. No silent download.

Run optional local engines with fixed profiles and constrained access. Show per-file progress, errors and a cancel action. Keep originals and create new outputs. Explain lossy conversion, discarded metadata, transparency flattening and unsupported tracks. A successful exit alone is insufficient. Verify type and usable output, then publish to an unoccupied destination. A multi-image PDF succeeds as one file or leaves no final output. No automatic opening.

### T9 · Quick launcher

Settings offers **Full search** (default) or **Quick launcher** for the existing global shortcut. The full window and tabs survive launcher use. Show a compact input with labelled groups for locally installed applications, Windows settings, indexed files and folders, permitted recent files and FFinder commands. Enter activates only the highlighted entry. Escape restores the prior state. A full-window action carries the search across. No second hotkey listener, plug-in or background crawler.

Start applications from validated local Start menu entries. Use a fixed list of settings destinations. Opening a file must never bypass the app launch checks. Offer Reveal for runnable or unrecognized file types, shortcuts and unknown associations. Never interpret a filename or typed expression as a command. Offer explicit arithmetic and unit modes, for example `= (12 + 8) * 3` and `= 2 GiB in MiB`. Parse a small grammar with length, depth, range, unit and division checks. Copy the answer on request. Do not retain calculations or queries. Keep the current tray shortcut's conflict handling, focus and screen-reader behavior.

### T10 · Tags

Attach several user-defined names and optional colors to files or folders without changing their filenames, streams or sidecars. Show names alongside color. Support create, assign, remove, rename, delete, filter and clear. Examples include `tag:work type:document`, `tag:"Needs review"` and `tag:work tag:invoice`. Multiple positive tags mean intersection. Combining tags with content narrows the candidate list before any content is read.

Use an explicit local tag store with one binding per selected path plus identity evidence. A same-volume rename made by FFinder can update a verified binding. For external changes, offer to relink only when identity can be checked. Never silently attach to a replacement, a matching filename, a different hard link or a new volume. Keep unresolved records in **Missing items** until repaired or forgotten. A folder tag describes the folder itself. It does not recursively label descendants.

## Contracts shared by the tools

### Ownership and job flow

| Owner today | Design responsibility |
| --- | --- |
| [GUI](../../../crates/ffinder-gui/src/lib.rs) and [navigation](../../../crates/ffinder-gui/src/navigation.rs) | Tool state, scope, focus, cancellation and reporting. Retain the unsafe-code prohibition. Reuse existing modal and worker patterns. |
| [Actions](../../../crates/ffinder-gui/src/actions.rs) and [Windows host](../../../crates/ffinder-app/src/file_actions.rs) | Safe, typed operations on reviewed inputs. Keep handles, process control and unsafe code inside private host modules. |
| [Parser](../../../crates/query-engine/src/lib.rs) and [IPC](../../../crates/ipc/src/lib.rs) | Share lexical rules for a separate client query split. Pass only ordinary metadata text to IPC 9. No change to ordinary service semantics, file browsing, CLI or protocol version is planned. |
| [Profile](../../../crates/user-profile/src/lib.rs), [layout saves](../../../crates/ffinder-gui/src/layout_save.rs), [trends](../../../crates/ffinder-gui/src/trends.rs) | Keep the current profile readable. Reuse validated local storage, stable lock and atomic replacement patterns for new, independent records. |
| [Tray](../../../crates/ffinder-app/src/tray_app.rs) | Global hotkey, launcher visibility, app handoff and safe exit. The standalone window has the tools without a second global shortcut. |

```mermaid
flowchart LR
  A[Action and visible scope] --> B[Freeze candidate list]
  B --> C[Validate current inputs]
  C --> D{Writes files?}
  D -- Yes --> E[Review and confirm exact outputs]
  E --> F[Verify again and apply]
  D -- No --> G[Bounded read worker]
  F --> H[Per-item report]
  G --> H
  H --> I[Refresh affected views]
```

Open the palette without filesystem work. Register built-in actions with ordinary exhaustive matches. Use a task-specific worker and a bounded channel when an action would block the UI. Do not introduce a general job service or a public plug-in interface. Poll by job ID, coalesce progress and keep terminal results distinct. A failed, cancelled or stale job never reports success. A cancellation stops new items, safely completes or unwinds the active step, and reports what already changed.

### Query and storage rules

- The GUI recognizes only unquoted field names `tag:` and `content:`. Quoted literals such as `"tag:work"` stay literal. Accept a bare value or one attached quoted value. Reject negated local fields, duplicate content clauses, malformed quotes and empty local values with a marked range. Keep existing metadata grammar and limits, including 4,096 bytes and 256 tokens for the whole query. Preserve the remaining source spans, including quotes and negation. Reuse the parser's tokenizer rather than splitting on spaces.
- Without metadata, tags define a finite source including folder bindings. A content term alone needs explicit scope. Combining tags and content uses only the verified tagged files. Never descend into tagged folders implicitly. For mixed queries, intersect indexed rows with bindings before reading contents. Never use local hits as a remote offset. Keep metadata filters and negations when offering typo corrections. Never issue an ordinary search on Enter while a local field is pending.
- On explicit save keep a tagged smart folder's expression and resolved tag IDs together in the tag catalog. Old names alone cannot authorize later selection. Leave the existing profile format unchanged. Refuse to persist a content term in a smart folder, profile, recent query list, error report or diagnostic log. Local fields must be intercepted before every submission route, including Enter, edits, retries, saved searches and filter application. Preserve ordinary `parse_query` behavior for IPC and the CLI.
- Use the trusted per-user FFinder directory for independent, versioned data files. Reject redirected, remote and reparse paths. Verify ownership, restricted access and file and parent identities at each use, including lock and temporary files. Reject unexpected hard links. Never infer consent from a custom profile. Lock a stable sibling file for a short read, version check, merge and atomic replacement across processes. On contention, corruption, newer schema or write failure, preserve prior data and offer retry. Disabling storage must invalidate outstanding writers. No automatic history of operations beyond explicit saved collections, tags and their saved searches, active recovery and the disclosed undo record. Data at rest includes unencrypted local paths. Provide separate clear controls.
- A tag or collection references a path with a stable volume and file ID. Only a collection can retain an unresolved path without an ID. The [Windows identity record](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_id_info) identifies open files, not a forever guarantee against ID reuse. Keep a creation-time check as corroboration and mark ambiguity unresolved. Resolve each path again on use. A process lacking permission cannot regain access through a stored record.

### Read boundaries

Treat index rows, stored paths and tool inputs as untrusted. Resolve exact local components with current user access before opening data. Reject lossy or ambiguous paths, remote devices, reparse traversal and offline recall. For direct folder walks show recursion, exclusions and omissions, and prune excluded subtrees before reading. Verify the opened object against reviewed identity and metadata, then check for changes before accepting bytes or showing a match. If metadata alone cannot identify the original, review the live object first. Hold verified input handles or an equivalent stable snapshot during sensitive reads. Never reopen a display string as authority. Shell handoffs disclose that the recipient receives paths, which can later change.

### Write protocol

1. **Prepare.** Freeze source paths, order, destination parent, expected type, identity and relevant size/time metadata. Validate regular local entries and ancestors without following links. Reject ambiguous paths, unsupported device/UNC/mapped drives, stream selectors in paths, reparse points, cloud recall and overlapping ancestor selections. Reject copying a tree inside itself. Freshly enumerate reviewed descendants with the same checks. Mark unknown permissions and exclusions. No silent omission.
2. **Review.** Present final names and byte totals, conflicts, skipped items and undo limits. The selected plan becomes immutable on confirmation. Changing a rule, target or order invalidates it. No user-data overwrite. Reject duplicate and case-equivalent outputs. A verified rename participant may vacate its own name, including for a case change. Otherwise an occupied destination requires a different name or explicit skip. Never infer consent from a previous batch.
3. **Apply.** Serialize competing file changes, including existing Recycle Bin actions, under a per-account lock, separate from short-lived metadata locks. Revalidate identity, parent chain and availability at the point of use. For renames and moves use handle-bound changes and [no-replace rename](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_rename_info) on the same volume. Stage new output privately on the destination volume. Keep control of its identity and contents through validation and publication without replacement. Preserve origin security markings or block publication when they cannot be retained or propagated safely. If safety cannot be established, fail closed. Paths can change outside the app. A preview is not a transaction.
4. **Recover.** Journal **every** rename, same-volume move and undo before the first change. Keep one unresolved batch separate from the last successful rename's undo record. Record ordered transitions, source, stage and destination paths, parent identities, item IDs and expected metadata. Persist intent before each transition and outcome afterward. On interruption reconcile all names against the whole batch. Require a new review to finish or restore. Never replay a record automatically. A missing, conflicting or untrusted record grants no authority. Stop on uncertainty. Only a new completed rename replaces the last undo, with prior disclosure. Successful undo consumes that record. For new outputs, keep verified completed files and clean up only proven job-owned temporary objects. Report uncertain leftovers for inspection.
5. **Report.** Show completed, skipped, failed, cancelled and recovery-required items with useful reasons. Refresh affected scopes without forcing a drive scan. Only verified successful renames and moves update bindings. Preserve failed items on the shelf. The [Recycle Bin rules](../../adr/0012-file-actions-boundary.md) still govern cleanup. There is no permanent deletion path.

### Starting limits and rollout

These are proposed ceilings for the first implementation. Exercise both sides of each limit with small test fixtures. Show a partial result and explain how to narrow it. A write that exceeds a limit stops before confirmation. Storage never evicts a saved collection or tag silently.

| Resource | Starting policy |
| --- | --- |
| Selection and review | 1,000 shelf entries or renamed items. Up to 10,000 expanded manifest entries and 64 directory levels. Limit candidate collection to 100,000 raw index rows or 64 MiB retained, whichever comes first. Stream bulk data. |
| Local records | 16 MiB per catalog or recovery file. 100 saved collections and 10,000 tag bindings. Reject a record that cannot fit. |
| Content | 10,000 candidate files, 32 MiB per plain file, 1 GiB read per job, 1,000 displayed hits. Existing document limits of 8 MiB input, 1 MiB expanded text and 64 KiB excerpt. |
| Compare and similarity | Inline diff up to 2 MiB per side with bounded edit work. Stream up to 4 GiB per comparison job. Up to 2,000 image candidates with bounded thumbnail memory. Stop broad groups at a reported comparison limit. |
| Archive | 4,096 members, 64 levels, 1 GiB per expanded member and 4 GiB expanded per job, with a separate 8 GiB raw read budget. Enforce actual streamed bytes even if headers lie. No nested extraction. |
| Work and UI | One foreground tool job per window, at most two readers for a job, at most one mutating batch per account. Queue at most 32 bounded batches within a 4 MiB buffer budget plus a dedicated terminal signal, poll cancellation between chunks, and separate UI work from blocking OS calls. |

**Release decisions.** Keep [local-only verification](../../../scripts/verify-rust.ps1). No version bump, download, auto-install or publication follows from these documents. A reviewed plan cannot substitute for runtime threat review. Apply [the capability process](../../32_v2_advanced_foundation.md) before implementing new extraction, persistent metadata or external processing. Distinguish model-only limits from approved runtime policy. Retain the existing signed updater, private pipe and [shell boundary](../../adr/0004-shell-integration-security.md). The [execution plan](../plans/2026-12-28-file-tools.md) defines tests, rollbacks and what happens if a provider is unavailable.
