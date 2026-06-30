# Architecture Design

Status: [Inference-heavy architecture proposal]

## Architecture summary

The project should use a split architecture:

- **Indexer Service:** privileged Windows service responsible for volume enumeration, journal reading, folder scanning, persistence, and serving query requests.
- **Query Engine:** in-process service component that evaluates parsed queries over immutable index snapshots.
- **Clients:** GUI, CLI, local API, optional remote API.
- **Workers:** sandboxed helper processes for metadata/content extraction.

The service owns the index. Clients never read or mutate index files directly.

## Phase 0 hardening decisions

The implementation baseline is constrained by `12_phase_0_review.md` and `13_decision_log.md`.

MVP defaults:

- **Security mode:** explicit local system-wide metadata mode. The service may return indexed names and paths to authorized local clients without ACL filtering, but setup must warn users that this is not enterprise ACL-aware mode.
- **IPC:** Windows named pipes with protocol version negotiation, request size limits, cancellation IDs, paging, generation IDs, client identity capture, and structured errors.
- **Persistence:** project-owned snapshot directories, atomic manifest pointer, WAL/update log, and journal checkpoints that are persisted only after a snapshot generation is published.
- **Query scope:** reduced grammar: literals, quoted phrases, implicit AND, unary NOT, `ext:`, `path:`, `type:`, `size:`, and `modified:`.
- **GUI toolkit:** `egui`/`eframe` for MVP.
- **Distribution:** GitHub repository plus GitHub Releases with portable ZIP, MSI installer, checksums, and source-build instructions.
- **Deferred:** remote API, content indexing, property indexing, plugin SDK, regex, public compatibility claims, and ACL-aware enterprise mode.

## High-level component diagram

```mermaid
flowchart TB
    subgraph Clients
        GUI[Desktop GUI]
        CLI[CLI]
        API[Local HTTP API Optional]
    end

    subgraph Service[Windows Indexer Service]
        IPC[IPC Server]
        Query[Query Engine]
        Snap[Snapshot Manager]
        Store[Persistent Store]
        Vol[Volume Manager]
        USN[NTFS/ReFS Journal Readers]
        Folder[Folder Scanner + Watchers]
        Policy[Policy + ACL Layer]
        Obs[Diagnostics + Metrics]
    end

    subgraph Workers[Isolated Workers]
        Prop[Property Extractor]
        Content[Content Extractor]
        Hash[Hash Worker]
    end

    GUI --> IPC
    CLI --> IPC
    API --> IPC
    IPC --> Policy
    Policy --> Query
    Query --> Snap
    Snap --> Store
    Vol --> USN
    Vol --> Folder
    USN --> Snap
    Folder --> Snap
    Snap --> Workers
    Workers --> Snap
    Service --> Obs
```

## Rust workspace proposal

```text
crates/
  core-model/
    FileKey, VolumeKey, ItemId, metadata structs, normalized string model
  winfs-usn/
    Windows volume enumeration, DeviceIoControl wrappers, USN parsing
  folder-indexer/
    Recursive scanner, network/FAT fallback, watcher integration
  index-store/
    Snapshot files, WAL, migrations, manifest, crash recovery
  name-index/
    String normalization, trigram/candidate indexes, extension/path indexes
  query-parser/
    Query grammar, parser, AST, validation diagnostics
  query-engine/
    AST evaluation, bitset operations, ranking, sorting, paging
  daemon/
    Windows service, lifecycle, service configuration, orchestration
  ipc/
    Named pipe protocol, request/response structs, cancellation
  cli/
    Command line client
  gui/
    Desktop application
  property-index/
    Windows Property System integration, built-in metadata providers
  content-index/
    Optional full-text indexing, sandbox coordination
  security/
    ACL checks, client identity, token handling, audit logging
  diagnostics/
    Metrics, tracing, health checks, diagnostic bundle
  plugins-sdk/
    Experimental external provider contracts
```

## Process model

```mermaid
sequenceDiagram
    participant User
    participant GUI
    participant Pipe as Named Pipe IPC
    participant Service
    participant Snapshot
    participant Volume as NTFS Volume

    User->>GUI: Type query
    GUI->>Pipe: SearchRequest(query, sort, offset, limit, generation)
    Pipe->>Service: Authenticated local request
    Service->>Snapshot: Evaluate query against current immutable snapshot
    Snapshot-->>Service: Result page + total estimate + generation
    Service-->>Pipe: SearchResponse
    Pipe-->>GUI: Result page
    GUI-->>User: Render virtualized result list

    Volume-->>Service: USN journal changes
    Service->>Snapshot: Apply batch to next mutable state
    Service->>Snapshot: Publish new immutable generation
```

## Index data model

[Inference]

Use dense, numeric internal IDs instead of object-per-file heap allocation.

```text
ItemId: u32 or u64
VolumeId: u32
NameId: u32
PathGeneration: u32

Item table columns:
  item_id
  volume_id
  file_key
  parent_item_id
  name_id
  attributes
  size
  created_time
  modified_time
  accessed_time optional
  recent_change_time
  security_fingerprint optional
  item_kind
  flags

Name table:
  name_id
  original_name
  normalized_name
  extension_id

Volume table:
  volume_id
  volume_guid
  mount_points
  filesystem_type
  journal_id
  next_usn
  status
```

### Required edge-case model

Before implementing `core-model` or `index-store`, define these concepts explicitly:

- `FileKey`: enum that can represent `Ntfs64(u64)` and later `Refs128(u128)`.
- `ItemId`: dense internal row identifier, never a stable external identity.
- Path entry: a parent/name location that can reference a `VolumeKey + FileKey`.
- Hard links: multiple path entries may reference the same file identity.
- Reparse points: store `reparse_tag`; do not traverse by default in the NTFS MVP.
- Tombstones: deleted entries remain as tombstones until snapshot compaction.
- Dirty volume state: journal gap, journal ID mismatch, or unsupported record version blocks replay and requires rebuild.

## Persistent store

Recommended design:

- Snapshot manifest.
- Append-only item segments.
- Append-only name segments.
- Volume metadata file.
- Journal checkpoint file.
- WAL/update log for crash recovery.
- Last-known-good snapshot pointer.
- Schema version and migration state.

Snapshot/checkpoint commit ordering:

1. Append a WAL batch with `start_usn`, `end_usn`, update count, and checksum.
2. Apply the batch to a mutable generation.
3. Write and validate the new snapshot directory.
4. Atomically publish the manifest pointer for the new generation.
5. Persist `next_usn = end_usn + 1` only after manifest publication succeeds.
6. On startup, load the last published generation, validate its checkpoint, replay newer WAL entries if valid, or mark the volume dirty.

```mermaid
flowchart LR
    WAL[Update Log] --> Builder[Snapshot Builder]
    SegItems[Item Segments] --> Builder
    SegNames[Name Segments] --> Builder
    Manifest[Manifest] --> Loader[Index Loader]
    Builder --> NewSnap[New Snapshot Directory]
    NewSnap --> Manifest
    Manifest --> Loader
```

## Query architecture

Pipeline:

1. Parse query into AST.
2. Normalize literals according to mode.
3. Select candidate generator per term.
4. Evaluate smallest candidate set first.
5. Compose bitsets for AND/OR/NOT.
6. Apply field filters.
7. Apply ACL/policy filter if enabled.
8. Rank and sort.
9. Return requested page.
10. Continue async computation for expensive sorts if needed.

Candidate sources:

- Trigram index for substring terms length >= 3.
- Extension index for `ext:`.
- Path token index for `path:`.
- Date/size range indexes.
- File/folder bitsets.
- Regex prefilter using extracted literals.
- Linear SIMD scan for very short terms.

MVP query constraints:

- One- and two-character terms must use a bounded scan or specialized short-term path, not an unbounded trigram assumption.
- Global sorting must be correct for the requested sort field. Page-only sorting is allowed only when documented as approximate and not used for default result ordering.
- Regex is deferred unless explicit time, memory, and candidate-count limits are implemented.
- Query cancellation must interrupt candidate generation, filtering, sorting, and result serialization.

## IPC model

[Inference]

Use named pipes for local client/service communication on Windows.

Request types:

- `SearchRequest`
- `CancelRequest`
- `OpenRequest`
- `StatusRequest`
- `RebuildRequest`
- `VolumeListRequest`
- `SettingsGetRequest`
- `SettingsSetRequest`
- `ExportRequest`
- `DiagnosticsRequest`

Response types:

- `SearchResponse`
- `ErrorResponse`
- `StatusResponse`
- `ProgressEvent`
- `IndexGenerationEvent`

Key properties:

- Cancellable searches.
- Generation-aware paging.
- Stable protocol version.
- Structured error codes.
- Per-client identity.
- Audit metadata for privileged operations.

MVP protocol requirements:

- Version negotiation request before other commands.
- Request IDs and cancellation IDs.
- Maximum serialized request size and maximum page size.
- Error codes for unsupported protocol version, unauthorized operation, dirty volume, stale generation, invalid query, cancelled query, and internal failure.
- Admin operations such as rebuild and settings mutation must be authorization-gated separately from search.

## GUI architecture

Core GUI screens:

- Search window.
- Settings window.
- Index status window.
- Volume/folder configuration window.
- Diagnostics window.
- About/legal window.

Search UI requirements:

- Virtualized table.
- Async icons.
- Async preview, later.
- Keyboard-first navigation.
- Query validation hints.
- Result match highlighting.
- Sort-state persistence.
- Per-window query state.

## Service lifecycle

```mermaid
stateDiagram-v2
    [*] --> Starting
    Starting --> LoadConfig
    LoadConfig --> LoadSnapshot
    LoadSnapshot --> ValidateVolumes
    ValidateVolumes --> ReplayJournals
    ReplayJournals --> Ready
    Ready --> ServingQueries
    Ready --> ApplyingUpdates
    ApplyingUpdates --> PublishGeneration
    PublishGeneration --> Ready
    Ready --> RebuildVolume
    RebuildVolume --> PublishGeneration
    Ready --> Shutdown
    Shutdown --> Checkpoint
    Checkpoint --> [*]
```

## Deployment model

MVP:

- MSI installer built with WiX Toolset after service paths stabilize.
- Portable ZIP for early/pre-alpha builds.
- Windows service installed under controlled account.
- GUI installed per-user or machine-wide.
- CLI on PATH.
- Portable mode without full service features.
- GitHub Releases as the primary binary distribution channel.

Later:

- Winget package.
- Chocolatey package.
- Gitea/GitHub releases.
- Signed binaries.
- Enterprise policy templates.
- Silent install parameters.

## Recommended technology choices

[Inference]

| Area | Recommendation | Rationale |
|---|---|---|
| Core language | Rust | Memory safety, performance, strong concurrency model. |
| Windows APIs | `windows` / `windows-sys` crate | Direct bindings to public Windows APIs. |
| UI MVP | egui / eframe | Rust-native, permissive, fast iteration, adequate for virtualized MVP UI. |
| CLI | clap | Mature Rust CLI ecosystem. |
| Serialization | postcard/bincode/serde or Cap’n Proto | Low-overhead IPC payloads. |
| Logging | tracing | Structured spans/events. |
| Metrics | metrics/prometheus optional | Diagnostic and benchmark support. |
| Content index | Tantivy later | Full-text search library in Rust. |
| Config | TOML/JSON + schema version | Human-readable and policy-friendly. |
| Tests | cargo-nextest + custom Windows integration harness | Better test execution and reporting. |
| Installer | WiX Toolset MSI + portable ZIP | Supports Windows service installation and simple early distribution. |
