# ADR 0009: Change Journal Without Administrator Rights

Status: accepted

Date: 2026-12-23

## Context

FFinder repeated a full scan of every folder root every five minutes, and once more right after startup, in case its watcher had missed a change. On three real drives with 11.6 million entries, one pass needs about 8 million file system calls and reads 1.5 GB of folder listings.

NTFS keeps a journal of all changes. Reading its records with names, or listing the file table, needs administrator rights. FFinder runs without them. Windows also offers `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`, which leaves out the names but keeps the file and folder IDs.

## Decision

`winfs-usn` reads this journal and turns the IDs into folder paths. The unsafe boundary of ADR 0001 grows by:

- `CreateFileW` on the root folder of the drive, for attributes only.
- `DeviceIoControl` with `FSCTL_READ_UNPRIVILEGED_USN_JOURNAL`.
- `OpenFileById`, for attributes only, and `GetFinalPathNameByHandleW`.

Handles stay inside `winfs-usn`. Callers receive owned paths and a position in the journal.

A full scan stores the journal position from before it started. A later check reads the records since then. A folder that was created or moved is read with everything inside. For any other record, only the parent folder is listed, one level deep, with the scanner's own code.

A full scan still runs:

- for the first index, and after a start if there is no usable saved index ([ADR 0011](0011-saved-index-with-journal-position.md)),
- if the drive has no journal, the journal was replaced, or it no longer reaches back far enough,
- if more than 50,000 folders or 500,000 rows are affected,
- once a day.

Since 0.5.1, a single changed path that cannot be rechecked safely also asks the journal first. Before, it caused a full scan. A scan that follows a failed check waits, so that such scans use at most a tenth of the time. A busy system drive can fill its journal in half an hour.

A drive without a journal gets a routine full scan every 30 minutes instead of every five. The watcher still reports its changes, and lost changes still cause a scan at once.

## Consequences

- Routine checks cost as much as the changes, not as much as the drive.
- Another user's journal records are visible as IDs. FFinder drops every ID whose folder it cannot open with the user's own rights, and logs none.
- If a file has several names in different folders, a change can show under only one of them until the daily scan.

## Alternatives Considered

- Administrator service that reads the file table: fastest first index, but it adds an elevated component and must filter results by user. It can be added later as an option.
- Longer scan interval only: less work, but missed changes stay longer.

## Validation

- A test on a real volume checks changed, moved, deleted and outside folders, an exchanged journal and an expired position.
- The random test compares an index that only learns from the journal with a fresh scan, over 300 rounds of file and folder edits.
