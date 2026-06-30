# Technical Challenges and Proposed Solutions

Status: [Inference-heavy technical analysis]

## 1. NTFS initial enumeration

### Challenge

Recursive directory walking is too slow for Everything-class startup behavior on large disks. NTFS stores file metadata in the Master File Table, and Windows exposes documented control codes for enumerating records. The project must use documented Windows APIs rather than scanning folders as the primary local-volume path.

### Proposed solution

- Open volume handles such as `\\.\C:`.
- Query volume filesystem type.
- Query USN journal state.
- Enumerate file records through documented Windows APIs.
- Parse USN record variants.
- Store file reference, parent reference, name, attributes, timestamps, and size.
- Reconstruct paths from parent relationships.
- Use folder scanning only as fallback.

### Implementation notes

- Wrap unsafe Windows API calls in a narrow Rust crate.
- Keep raw structs isolated from application model structs.
- Support record version detection.
- Build test fixtures for record parsing.
- Add runtime checks for buffer alignment and record length.

## 2. USN journal replay

### Challenge

Changes happen while the app is closed and while it runs. The index must catch up quickly. Journal reset, truncation, or ID changes can invalidate incremental assumptions.

### Proposed solution

- Store journal ID and next USN per volume.
- On startup, compare stored journal ID with current journal ID.
- If compatible, replay changes from next USN.
- If incompatible, mark volume dirty and rebuild.
- Batch updates and publish index generations.
- Expose journal status in diagnostics.

### Failure behavior

- Journal mismatch: rebuild required.
- Volume offline: keep stale snapshot with visible status.
- Parse error: stop volume reader, report diagnostic, allow rebuild.
- Update backlog too large: throttle query-side expensive work.

## 3. File identity and volume identity

### Challenge

A path is not stable. Files can be renamed or moved. ReFS can use wider identifiers. Removable volumes can return with different mount points.

### Proposed solution

- Use `VolumeKey + FileKey` as internal identity.
- Treat path as a derived value.
- Support 64-bit and 128-bit file IDs.
- Store mount points separately from volume identity.
- Allow multiple mount points per volume.
- Detect volume serial/GUID changes.

## 4. Path reconstruction and rename storms

### Challenge

A directory rename can affect millions of descendant paths. Rebuilding full paths eagerly is wasteful.

### Proposed solution

- Store parent-child graph.
- Store original names and normalized names separately.
- Resolve full paths lazily.
- Cache resolved paths with generation numbers.
- On parent/name update, invalidate cache by generation.
- Avoid descendant rewrites where possible.

## 5. Search latency

### Challenge

Users expect visible results on each keystroke. Naive SQL LIKE scans or regex over every path can become too slow.

### Proposed solution

- Keep the hot name/path index in memory.
- Use a trigram index for substring search.
- Use extension and kind bitsets.
- Use date/size sorted arrays for range queries.
- Use compressed bitsets for candidate sets.
- Evaluate the most selective terms first.
- Cancel stale queries when the user types again.
- Return first page quickly, then refine totals/sorts.

## 6. Sorting at scale

### Challenge

Sorting millions of matches can cost more than finding them.

### Proposed solution

- Maintain fast-sort indexes for common fields.
- Defer expensive sorts.
- Sort only requested page where acceptable.
- Cache sorted result IDs by query hash and index generation.
- Show sort progress if needed.
- Avoid blocking the UI on full sort completion.

## 7. Memory usage

### Challenge

A Rust struct per file with owned strings will waste memory and degrade cache locality.

### Proposed solution

- Use columnar storage.
- Use dense numeric item IDs.
- Intern names and extensions.
- Store normalized variants only where useful.
- Store optional indexes only when configured.
- Use memory-mapped snapshots for cold data.
- Use compact timestamp representation.

## 8. Folder indexing and network shares

### Challenge

Network paths and non-NTFS filesystems cannot rely on local NTFS journal behavior.

### Proposed solution

- Provide a separate folder-indexing engine.
- Use recursive scan plus watcher where available.
- Add periodic reconciliation.
- Detect offline paths.
- Mark folder index freshness.
- Avoid claiming the same real-time quality as NTFS/ReFS mode.
- Later: support remote indexer agents on file servers.

## 9. ACL and metadata visibility

### Challenge

A privileged indexer may discover names and paths the user should not see. Filename disclosure can be sensitive.

### Proposed solution

- Use service/client boundary.
- Authenticate local IPC clients.
- Associate search requests with client token identity.
- Add optional query-time ACL filtering.
- Cache directory ACL decisions by security descriptor fingerprint.
- Make enterprise ACL-aware mode explicit.
- Document performance tradeoffs.

## 10. Security of content/property extractors

### Challenge

File parsers and metadata extractors are frequent attack surfaces. Third-party shell/IFilter handlers can run native code.

### Proposed solution

- Run extractors in isolated worker processes.
- Use job object limits.
- Use low-integrity execution where possible.
- Apply file size/time limits.
- Restrict content indexing to allowlisted roots/extensions.
- Keep filename index independent from content index.
- Crash worker on malformed content, not service.

## 11. Persistent store corruption and migration

### Challenge

A crash during update or migration can corrupt state. Index rebuilds can be expensive, but corrupted state is worse.

### Proposed solution

- Use manifest-based snapshots.
- Write new snapshots to temporary location.
- Publish by atomic manifest update.
- Keep previous good snapshot.
- Use WAL for journal replay progress.
- Version all on-disk formats.
- Prefer rebuild over risky partial repair.

## 12. Removable and offline volumes

### Challenge

Users expect search results for disconnected drives, but live operations must not misrepresent availability.

### Proposed solution

- Store volume identity separately from mount points.
- Keep last-known snapshot for offline volumes if enabled.
- Label offline results clearly.
- Disable direct open operations when offline.
- Reconcile on reconnect.
- Support user-forced purge.

## 13. Query language complexity

### Challenge

A powerful query language becomes a maintenance burden if the grammar is ambiguous.

### Proposed solution

- Define a formal grammar.
- Build a parser with clear AST.
- Add query diagnostics.
- Keep compatibility-inspired concepts but distinct syntax docs.
- Add golden tests for every query feature.
- Add fuzz testing for parser stability.

## 14. UI performance

### Challenge

A fast backend can still feel slow if the UI requests too much or blocks on icons/thumbnails.

### Proposed solution

- Virtualize result rows.
- Page results from service.
- Load icons asynchronously.
- Cancel old requests.
- Debounce typing slightly but keep perceived immediacy.
- Use stable result generation IDs.
- Avoid full-table transfers.

## 15. Remote access

### Challenge

A remote search API can leak file names or expose file download behavior unexpectedly.

### Proposed solution

- Remote API disabled by default.
- Localhost-only by default.
- TLS required for non-local binding.
- Token or mTLS authentication.
- No remote file download by default.
- Audit all remote queries.
- Rate limit.
- Path remapping and policy controls.

## 16. Open-source maintainability

### Challenge

Filesystem-specific Rust code plus Windows service behavior can become hard for contributors.

### Proposed solution

- Keep unsafe code in small crates.
- Document invariants near unsafe blocks.
- Provide fake volume/index test harness.
- Provide generated test corpus.
- Provide architecture decision records.
- Use CI on Windows.
- Add benchmark gates for core query paths.
