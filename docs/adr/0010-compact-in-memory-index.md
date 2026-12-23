# ADR 0010: Compact Index in Memory

Status: accepted

Date: 2026-12-23

## Context

Each entry kept its full path twice and a list entry for nearly every sequence of three letters in it. That is more than 300 bytes for short paths and more for real ones. Three real drives with 11.6 million entries did not fit into the 768 MiB budget, so most files of the second drive and all of the third were missing.

## Decision

- Each root stores every distinct name once, with a lower case copy for searching. The original is stored too if it differs.
- Folders form a tree of names. An entry refers to its folder and its name, and has no path of its own.
- Sizes, dates and kinds are separate columns.
- The three-letter index is removed. A search checks every distinct name and every folder once. After that, each entry needs two lookups.
- Entries are kept in path order. Unsorted results now come in that order for each root.
- The scanner adds entries directly to this structure and never holds all full paths.
- Saved indexes use format `FFIDX003`, later replaced by the format of [ADR 0011](0011-saved-index-with-journal-position.md). Older files are ignored and replaced after the next complete scan.
- The limit per root rises from 2 million to 20 million entries. The memory budget stays at 768 MiB and remains the limit in practice.

## Consequences

- A rare search term no longer gets a shortcut. Search time grows with the number of distinct names and entries.
- Regular expressions that no other term narrows down build the path of every entry and are the slowest searches.
- Names that are no longer used stay in memory after merged updates, until the next full scan.

## Alternatives Considered

- Compressed three-letter lists: still one entry per letter sequence and path, and slower updates.
- Keeping the index on disk: less memory, but a much larger change to updates and crash safety.

## Validation

- A test compares every possible part of a set of paths with a plain text search.
- The random edit test compares updates with fresh scans.
