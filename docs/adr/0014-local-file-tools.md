# ADR 0014 · Local file tools and recovery

Status: accepted for milestone A, 2026-12-29. See the [review](../superpowers/plans/2026-12-28-file-tools/review.md) and [implementation plan](../superpowers/plans/2026-12-28-file-tools/a-operations.md).

## Context

Selection order, file identity and availability can change between search and execution. Multiple Explorer windows can use the same local data. A crash can split a rename cycle.

## Decision

- Keep all work in the signed-in interactive process. No new indexing or IPC authority. Maintain the GUI ban on unsafe code. Windows calls, owned handles, local storage security checks and Restart Manager sessions stay in private application modules behind safe file actions.
- Accept explicit files and shelf references only. Verify local drives, ancestors, types, identity and time against open objects. Block reparse traversal, remote paths, device or stream selectors and online-only data. Keep FFinder's own data and temporary files out of mutation targets. A stale record cannot authorize a different object.
- A shelf is in memory until explicitly saved. Saved collections contain local paths. Protect recovery data using Windows user-scope DPAPI and validate it again on use. This cannot defend against malicious programs running as the same user. Use bounded versioned formats, exclusive stable locks and flushed atomic replacement under trusted local per-user storage. Reject unverifiable ownership or redirection, links, stale writes and unsupported formats. Never use a user-selected profile path for these stores. Clear removes references only.
- Use [Restart Manager](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmgetlist) to list current-session users of one file. Recheck process identity, start time, visible window and session before activation. Never terminate, restart or close another process. Zero results do not prove availability.
- Adopt the reviewed [write protocol](../superpowers/specs/2026-12-28-file-tools-design.md#write-protocol). Confirm before applying, serialize mutations across windows, recheck after locking and forbid destination replacement. Use [handle-bound rename](https://learn.microsoft.com/en-us/windows/win32/api/winbase/ns-winbase-file_rename_info) for same-volume regular files. Persist intent and progress for every transition including undo. Keep pending work separate from the last successful rename. Require explicit reconciliation on interruption, never auto-replay. Keep search available while recovery blocks new mutations.
- Creation time is part of the reviewed identity, but NTFS name tunneling rewrites it when a file is renamed onto a recently used name. Restore it on the held handle after every rename. Finish and Restore identify a file by volume, file ID and type alone: a rename never alters contents, so a file edited since the stop is still the same object. New changes and undo also require the reviewed creation time, size and write time.
- Recovery judges each file on its own. It moves those it can verify, leaves the others as they are and keeps the whole record pending. Export writes a readable list of original, temporary and intended names, or the raw bytes when the record cannot be decoded.
- Only a file standing on a wanted name takes a temporary name first (swaps, cycles, chains and case changes).
- Where the private store cannot be opened and its folder was never created, the Recycle Bin and updates proceed, since no change can be running or pending. An existing folder that fails its checks refuses both, because it may hold an unresolved record.
- The Recycle Bin notes volume, file ID and kind when it asks, without following links or recalling cloud files. It refuses the whole batch if one differs just before the shell call. An item that cannot be opened or numbered when the question opens is not compared (one that was numbered then and cannot be read later is refused), so nothing 0.7.0 accepted is refused. Edits in place keep the identity.
- Copy through private, exclusive staging with bounded reads, source and destination validation, byte verification and no-replace publication. Refuse cases where stream or origin protection would be lost. Cross-volume moves require a separate copy and user decision about the original. Folder moves are excluded. Defer update installation and ordinary exit during active changes.
- No new third-party file manager or remote component. Reuse existing Windows bindings, profile, locking, time and bounded regular expression dependencies when appropriate.

## Consequences and alternatives

Direct path-based bulk writes can overwrite a replacement or follow a redirected directory. A blanket rollback can overwrite another user's subsequent edits. Refuse uncertain writes and report recoverable steps instead. Clipboard, drag and existing shell recycling still hand paths to Windows, where another program may change them. They cannot promise an atomic batch.

## Validation

Use temporary local fixtures to test replacements, aliases, collisions, recovery, cancellation and competing writers. Check the command palette with synthetic input and accessible labels. Verify physical gestures and multi-account behavior separately. This decision does not approve later document extractors, external tools or a release.
