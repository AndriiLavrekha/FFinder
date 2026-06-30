# Feature and Functionality Inventory

Status: [Partly source-derived, partly inference]

This inventory describes the feature surface for an Everything-class tool while keeping the proposed open-source product distinct.

## 1. Indexing features

### Local filesystem indexing

- NTFS volume discovery.
- NTFS initial enumeration through documented volume metadata APIs.
- NTFS change replay through USN journal records.
- ReFS discovery and indexing.
- ReFS 128-bit file identifier handling.
- Removable NTFS/ReFS volume indexing.
- Offline-volume retention.
- Manual volume enable/disable.
- Index rebuild per volume.
- Dirty-volume detection and rebuild recommendation.
- Per-volume health/status view.

### Folder indexing fallback

- Recursive folder scan for non-NTFS/non-ReFS locations.
- FAT/FAT32/exFAT folder scan mode.
- Network share folder scan mode.
- Mapped drive indexing.
- UNC path indexing.
- Periodic rescan policy.
- Real-time folder watcher where available.
- Offline network path handling.
- Stale index warning.
- Per-folder include/exclude rules.

### File list / offline media support

- Export indexed file list.
- Import static file list.
- Search offline snapshots.
- Compare two file list snapshots.
- Reconcile file list with live index.
- Optional custom schema instead of copying any proprietary EFU behavior.

### Include/exclude model

- Include paths.
- Exclude paths.
- Exclude hidden files.
- Exclude system files.
- Exclude specific extensions.
- Exclude large directories.
- Exclude removable volumes.
- Exclude network paths.
- Gitignore-style rules for selected roots.
- Policy-based global exclusions.

### Indexable metadata

- Filename.
- Full path.
- Parent path.
- Extension.
- Item type: file/folder/symlink/reparse point.
- File attributes.
- Size.
- Created time.
- Modified time.
- Accessed time, optional.
- Recent-change timestamp from journal processing.
- Volume ID.
- File ID.
- Parent file ID.
- Security descriptor fingerprint, optional.
- Run/open count, optional.
- User tags/notes, optional.

## 2. Search/query features

### Basic search

- Search-as-you-type.
- Filename substring search.
- Path substring search.
- Exact phrase search.
- Wildcards.
- Extension search.
- File-only search.
- Folder-only search.
- Case-sensitive mode.
- Case-insensitive mode.
- Diacritic-insensitive mode.
- Whole-word mode.

### Boolean search

- AND composition.
- OR composition.
- NOT composition.
- Parenthesized grouping.
- Quoted literals.
- Escaping special characters.

### Fielded search

- `name:`
- `path:`
- `parent:`
- `ext:`
- `type:`
- `size:`
- `modified:`
- `created:`
- `changed:`
- `volume:`
- `drive:`
- `depth:`
- `hash:`, future.
- `content:`, future.
- `property:`, future.

### Date and size queries

- Size comparisons.
- Size ranges.
- Date comparisons.
- Relative dates: today, yesterday, last hour, last week.
- Date ranges.
- Recent changes view.
- Largest files view.
- Oldest/newest files view.

### Regex and advanced search

- Regex mode.
- Regex literal prefiltering.
- Fuzzy matching, optional.
- Prefix/suffix search.
- Tokenized path search.
- Search only current results.
- Search within selected root.

### Saved search features

- Bookmarks.
- Named filters.
- Search history.
- Pinned searches.
- Favorite folders.
- Saved sort and columns per search.
- Shareable query URLs for local UI/API.

## 3. Result features

- Instant incremental result display.
- Virtualized result table.
- Sort by name.
- Sort by path.
- Sort by extension.
- Sort by size.
- Sort by modified date.
- Sort by created date.
- Sort by recent-change date.
- Sort by run/open count.
- Multi-column display.
- Configurable columns.
- Column presets.
- Result count.
- Selected-item details pane.
- Preview pane, later.
- Thumbnail/icon loading, async.
- Show match highlights.
- Explain why item matched, later.

## 4. File interaction features

- Open file.
- Open containing folder.
- Open command prompt/terminal at location.
- Copy full path.
- Copy filename.
- Copy parent path.
- Copy selected rows as text/CSV/JSON.
- Rename.
- Move.
- Delete to recycle bin.
- Shell context menu integration.
- Drag-and-drop to Explorer/other apps.
- Reveal in Explorer.
- Launch as admin, optional.
- Operation confirmation policy.
- Operation audit log.

## 5. History and launcher features

- Run/open history.
- Search history, opt-in.
- Frequency-based ranking.
- Recency-based ranking.
- Keyboard-first open.
- Quick launcher mode.
- Hotkey to show/hide window.
- Per-user history.
- Private mode with no history.

## 6. CLI and automation features

- CLI search.
- CLI JSON output.
- CLI CSV output.
- CLI path-only output.
- CLI result limiting.
- CLI sort options.
- CLI query validation.
- CLI daemon status.
- CLI rebuild command.
- CLI volume status command.
- CLI export/import file list.
- CLI benchmark command.
- Script-friendly exit codes.

## 7. API/server features

- Local IPC API.
- Local HTTP API, optional.
- Remote API, disabled by default.
- TLS for remote mode.
- Token or mTLS authentication.
- Query paging.
- Query cancellation.
- Streamed results.
- Admin status endpoints.
- Metrics endpoint.
- Policy-driven remote file access.
- Audit log.
- Rate limits.

## 8. Property indexing

- Windows Property System extraction.
- Built-in metadata extractors for common formats.
- User-defined metadata.
- Sidecar metadata files.
- Alternate data stream metadata, optional.
- Property schema registry.
- Property-specific indexes.
- Fast property sort for selected fields.
- Slow fallback for unindexed properties.

## 9. Content indexing

- Optional content indexing for selected roots.
- IFilter-based extractor support, isolated.
- Built-in text extraction for plain text/code/log files.
- PDF/doc extraction through sandboxed workers, optional.
- Archive traversal with depth/size limits.
- Full-text index separated from filename index.
- Content query field.
- Content snippets, optional.
- Content index size limits.

## 10. Duplicate and cleanup features

- Same-name duplicates.
- Same-size duplicates.
- Hash-based duplicates, optional.
- Incremental hashing queue.
- Large file discovery.
- Empty folder discovery.
- Temporary file discovery.
- Build artifact discovery.
- Age-based cleanup suggestions.
- Safe review workflow before destructive actions.

## 11. Developer-focused features

- Codebase search by filename/path.
- Build artifact locator.
- Crash dump locator.
- Log file locator.
- Recent generated files.
- Per-workspace filters.
- Git root detection.
- Ignore generated folders by policy.
- Build-system integration through CLI/API.
- Plugin indexers for custom artifact stores.

## 12. Observability and diagnostics

- Index status.
- Volume status.
- Journal status.
- Last indexed USN.
- Last scan time.
- Query latency percentiles.
- Result count metrics.
- Index size.
- Memory usage.
- CPU usage.
- Event log integration.
- Diagnostic bundle export.
- Self-check command.

## 13. Settings

- Per-user settings.
- Machine-wide policy settings.
- Portable mode settings.
- Indexing scope.
- Exclusion rules.
- UI preferences.
- Query syntax preferences.
- History preferences.
- Remote API preferences.
- Content indexing preferences.
- Resource limits.
- Log level.

## 14. Open-source project features

- Clear contribution guide.
- Architecture docs.
- Security model docs.
- Threat model.
- Roadmap.
- Issue templates.
- RFC process.
- Benchmark suite.
- Test corpus generator.
- Reproducible builds target.
- Signed releases, later.
- Windows installer.
- Portable ZIP.
- Changelog.
