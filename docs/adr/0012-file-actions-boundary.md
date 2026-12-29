# ADR 0012: File Actions Boundary

- Status: Accepted
- Date: 2026-12-24
- Related: ADR 0004 (shell integration), ADR 0005 (tray boundary)

## Context

People search for files to do something with them. Until now FFinder could
open a file, show it in its folder and copy its path. Copying files, dragging
them to other programs and moving them to the Recycle Bin need Windows shell
calls, which are unsafe in Rust. The last one also changes files, which
FFinder never did before.

## Decision

1. The window crate keeps `#![forbid(unsafe_code)]`. It defines the safe
   `FileActions` trait. `crates/ffinder-app/src/file_actions.rs` implements it
   and is the only place with these calls. No handle or pointer leaves it.
2. The calls run in the program of the signed-in user, with the rights of that
   user. The indexing service never changes files.
3. **Recycle Bin only.** FFinder asks first, shows the paths, and the focus is
   on Cancel. `IFileOperation` runs with `FOFX_RECYCLEONDELETE` and
   `FOF_WANTNUKEWARNING`. A progress sink also refuses every deletion that
   Windows does not mark for the Recycle Bin, for example on a network share.
   There is no permanent deletion, and Shift+Delete does nothing.
4. **Dragging copies or links, never moves.** A slip of the mouse in a list of
   search results should not relocate a file.
5. Dragging starts from a timer message, not from inside a frame. Its own
   message loop would otherwise stop the window from drawing.
6. Copying puts both the files and their paths on the clipboard, so that a
   paste works in Explorer and in a text field.

## 2026-12-29 amendment

[ADR 0014](0014-local-file-tools.md) extends the safe file-action boundary to checked local inspection, saved collections, read-only lock lookup, confirmed rename, recovery, undo, copy and same-volume moves. Recycle Bin actions share the mutation guard. Drag still offers only copy or link. No permanent deletion or replacement of user destinations is allowed.

## Alternatives considered

- **`SHFileOperationW`:** simpler, but can delete for good without telling the
  caller.
- **Starting Explorer or PowerShell for each action:** needs no unsafe code,
  but is slow, cannot drag, and passes paths through a command line.
- **A crate for drag and drop:** none is needed for five documented calls.

## Consequences

- `windows-sys`, already used for Windows Installer calls, gets more features.
- The COM tables are written by hand in the order of `shobjidl_core.h`.
- Tests cover the clipboard format, the refusal of permanent deletion, and a
  missing file. One ignored test moves real files to the Recycle Bin. Dragging
  needs a person with a mouse.
