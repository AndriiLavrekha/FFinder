# ADR 0011: Saved Index with Journal Position

Status: accepted

Date: 2026-12-23

## Context

Each start scanned every drive again, for more than two minutes on three real drives with 11 million entries. The saved index could not help with that, because it did not say up to which change it was current. Drives with folders that Windows does not let FFinder read were never saved, and that includes every system drive.

## Decision

- A saved index holds the change journal position from before its scan, the time of that scan and whether the scan was partial. Partial scans are saved too.
- A start loads the saved index, shows it and reads the journal from the saved position. Only changed folders are listed, as in [ADR 0009](0009-change-journal-without-administrator-rights.md).
- A second file per root holds the changes since the main file: hidden rows, new rows and a newer position. It is written after the first check of a start and then about every 30 minutes, or earlier when the journal grew by 8 MB (since 0.6.0), so the large main file stays as it is.
- The second file names the checksum of the main file it belongs to. If it is missing, damaged or belongs to another main file, the journal is read from the older position in the main file.
- The main file is written after a full scan that found changes, and when many changes were merged in memory.
- The format is `FFIDX004`. Older files are ignored.

A full scan still follows a start if there is no usable saved index, the drive has no journal, or the journal does not reach back to the position. The daily full scan counts from the saved scan time, so it also runs if FFinder was closed meanwhile. The journal is still read first, so that results become current sooner.

## Consequences

- Saved names of a system drive are now on disk if saving is on.
- After a crash or power loss, the journal covers the time since the last saved position.
- A drive without a journal shows saved results at once but is still scanned at each start.
- Restored rows are trusted for up to a day. The checksum finds damage, not manipulation.

## Alternatives Considered

- Saving when FFinder closes: loses the position after a crash and delays closing.
- Writing the whole index every time: hundreds of megabytes for a few changes.

## Validation

- Tests restart twice on a real volume, with a partly readable folder and with changes in between.
- A damaged, foreign or cut update is rejected.
- The recovery test kills the service repeatedly and damages one saved file.
