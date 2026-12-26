//! Foundational model types shared by FFinder crates.
//!
//! This crate intentionally contains no Windows API calls. Platform-specific
//! crates convert raw filesystem records into these project-owned types.

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};

/// Check that a path identifies a filesystem location independently of
/// the process working directory. Windows device namespaces are excluded.
#[must_use]
pub fn is_absolute_filesystem_path(path: &std::path::Path) -> bool {
    if path.as_os_str().as_encoded_bytes().contains(&0) {
        return false;
    }
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        path.is_absolute()
            && matches!(path.components().next(),
            Some(Component::Prefix(prefix)) if matches!(prefix.kind(),
                Prefix::Disk(_) | Prefix::UNC(..) | Prefix::VerbatimDisk(_) | Prefix::VerbatimUNC(..)))
    }
    #[cfg(not(windows))]
    {
        path.is_absolute()
    }
}

/// Dense internal identifier for an indexed item row.
///
/// `ItemId` is not a stable external identity and must not be serialized as a
/// durable file identity across snapshots.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ItemId(u64);

impl ItemId {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Dense internal identifier for an interned item name.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct NameId(u32);

impl NameId {
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Dense internal identifier for a known volume row.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct VolumeId(u32);

impl VolumeId {
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Stable filesystem identity within a volume.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FileKey {
    Ntfs64(u64),
    Refs128(u128),
    FileId128([u8; 16]),
}

/// Project-owned file identity scoped to one known volume.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct FileIdentity {
    volume_id: VolumeId,
    file_key: FileKey,
}

impl FileIdentity {
    #[must_use]
    pub const fn new(volume_id: VolumeId, file_key: FileKey) -> Self {
        Self {
            volume_id,
            file_key,
        }
    }

    #[must_use]
    pub const fn volume_id(self) -> VolumeId {
        self.volume_id
    }

    #[must_use]
    pub const fn file_key(self) -> FileKey {
        self.file_key
    }
}

/// Durable identity row for one dense snapshot item.
///
/// Names, parentage, kind, size, attributes, and lifecycle remain in
/// `ItemMetadata`; this row only binds a dense `ItemId` to a stable file
/// identity within a volume.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ItemRecord {
    item_id: ItemId,
    identity: FileIdentity,
}

impl ItemRecord {
    #[must_use]
    pub const fn new(item_id: ItemId, identity: FileIdentity) -> Self {
        Self { item_id, identity }
    }

    #[must_use]
    pub const fn item_id(self) -> ItemId {
        self.item_id
    }

    #[must_use]
    pub const fn identity(self) -> FileIdentity {
        self.identity
    }
}

/// Project-owned volume identity.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct VolumeKey {
    value: String,
}

impl VolumeKey {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }
}

/// In-memory table of interned item names.
#[derive(Clone, Debug, Default)]
pub struct NameTable {
    names: Vec<String>,
    by_name: HashMap<String, NameId>,
}

impl NameTable {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn intern(&mut self, name: impl Into<String>) -> NameId {
        let name = name.into();
        if let Some(id) = self.by_name.get(&name) {
            return *id;
        }

        let id = NameId::new((self.names.len() + 1) as u32);
        self.names.push(name.clone());
        self.by_name.insert(name, id);
        id
    }

    pub fn get(&self, id: NameId) -> Result<&str, NameTableError> {
        let index = id
            .get()
            .checked_sub(1)
            .ok_or(NameTableError::MissingName(id))? as usize;
        self.names
            .get(index)
            .map(String::as_str)
            .ok_or(NameTableError::MissingName(id))
    }
}

/// Name table lookup failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NameTableError {
    MissingName(NameId),
}

/// Project-owned volume row used by in-memory path reconstruction.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VolumeRecord {
    key: VolumeKey,
    root_path_prefix: String,
    root_file_key: FileKey,
}

impl VolumeRecord {
    #[must_use]
    pub fn new(
        key: VolumeKey,
        root_path_prefix: impl Into<String>,
        root_file_key: FileKey,
    ) -> Self {
        Self {
            key,
            root_path_prefix: root_path_prefix.into(),
            root_file_key,
        }
    }

    #[must_use]
    pub const fn key(&self) -> &VolumeKey {
        &self.key
    }

    #[must_use]
    pub fn root_path_prefix(&self) -> &str {
        &self.root_path_prefix
    }

    #[must_use]
    pub const fn root_file_key(&self) -> FileKey {
        self.root_file_key
    }

    fn root_path(&self) -> String {
        if self.root_path_prefix.ends_with('\\') {
            self.root_path_prefix.clone()
        } else {
            format!("{}\\", self.root_path_prefix)
        }
    }
}

/// In-memory table of known volumes.
#[derive(Clone, Debug, Default)]
pub struct VolumeTable {
    records: Vec<VolumeRecord>,
    by_key: HashMap<VolumeKey, VolumeId>,
}

impl VolumeTable {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn intern(&mut self, record: VolumeRecord) -> Result<VolumeId, VolumeTableError> {
        if let Some(id) = self.by_key.get(record.key()) {
            return Ok(*id);
        }

        let id = VolumeId::new((self.records.len() + 1) as u32);
        self.by_key.insert(record.key().clone(), id);
        self.records.push(record);
        Ok(id)
    }

    pub fn get(&self, id: VolumeId) -> Result<&VolumeRecord, VolumeTableError> {
        let index = id
            .get()
            .checked_sub(1)
            .ok_or(VolumeTableError::MissingVolume(id))? as usize;
        self.records
            .get(index)
            .ok_or(VolumeTableError::MissingVolume(id))
    }
}

/// Volume table lookup failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VolumeTableError {
    MissingVolume(VolumeId),
}

/// Coarse item kind derived by boundary crates from platform-specific metadata.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ItemKind {
    File,
    Directory,
    Other,
}

/// Index lifecycle state for an item row.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum ItemLifecycle {
    Active,
    Tombstoned,
    Dirty,
    Unknown,
}

/// Project-owned filesystem timestamps in 100ns ticks.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct ItemTimestamps {
    created_utc_100ns: u64,
    modified_utc_100ns: u64,
    accessed_utc_100ns: u64,
    changed_utc_100ns: u64,
}

impl ItemTimestamps {
    #[must_use]
    pub const fn new(
        created_utc_100ns: u64,
        modified_utc_100ns: u64,
        accessed_utc_100ns: u64,
        changed_utc_100ns: u64,
    ) -> Self {
        Self {
            created_utc_100ns,
            modified_utc_100ns,
            accessed_utc_100ns,
            changed_utc_100ns,
        }
    }

    #[must_use]
    pub const fn zero() -> Self {
        Self::new(0, 0, 0, 0)
    }

    #[must_use]
    pub const fn created_utc_100ns(self) -> u64 {
        self.created_utc_100ns
    }

    #[must_use]
    pub const fn modified_utc_100ns(self) -> u64 {
        self.modified_utc_100ns
    }

    #[must_use]
    pub const fn accessed_utc_100ns(self) -> u64 {
        self.accessed_utc_100ns
    }

    #[must_use]
    pub const fn changed_utc_100ns(self) -> u64 {
        self.changed_utc_100ns
    }
}

/// Named input for constructing an item metadata row.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemMetadataInput {
    pub item_id: ItemId,
    pub volume_id: VolumeId,
    pub file_key: FileKey,
    pub parent_file_key: Option<FileKey>,
    pub name: String,
    pub kind: ItemKind,
    pub size_bytes: u64,
    pub timestamps: ItemTimestamps,
    pub attributes: u32,
    pub lifecycle: ItemLifecycle,
}

/// Project-owned metadata row for one observed filesystem item.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ItemMetadata {
    item_id: ItemId,
    volume_id: VolumeId,
    file_key: FileKey,
    parent_file_key: Option<FileKey>,
    name: String,
    kind: ItemKind,
    size_bytes: u64,
    timestamps: ItemTimestamps,
    attributes: u32,
    lifecycle: ItemLifecycle,
}

impl ItemMetadata {
    #[must_use]
    pub fn new(input: ItemMetadataInput) -> Self {
        Self {
            item_id: input.item_id,
            volume_id: input.volume_id,
            file_key: input.file_key,
            parent_file_key: input.parent_file_key,
            name: input.name,
            kind: input.kind,
            size_bytes: input.size_bytes,
            timestamps: input.timestamps,
            attributes: input.attributes,
            lifecycle: input.lifecycle,
        }
    }

    #[must_use]
    pub const fn item_id(&self) -> ItemId {
        self.item_id
    }

    #[must_use]
    pub const fn volume_id(&self) -> VolumeId {
        self.volume_id
    }

    #[must_use]
    pub const fn file_key(&self) -> FileKey {
        self.file_key
    }

    #[must_use]
    pub const fn parent_file_key(&self) -> Option<FileKey> {
        self.parent_file_key
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn kind(&self) -> ItemKind {
        self.kind
    }

    #[must_use]
    pub const fn size_bytes(&self) -> u64 {
        self.size_bytes
    }

    #[must_use]
    pub const fn timestamps(&self) -> ItemTimestamps {
        self.timestamps
    }

    #[must_use]
    pub const fn attributes(&self) -> u32 {
        self.attributes
    }

    #[must_use]
    pub const fn lifecycle(&self) -> ItemLifecycle {
        self.lifecycle
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct ParentEntry {
    name_id: NameId,
    parent: Option<FileIdentity>,
}

/// In-memory parent/name graph for reconstructing paths from item metadata.
#[derive(Clone, Debug, Default)]
pub struct ParentGraph {
    names: NameTable,
    by_item_id: HashMap<ItemId, FileIdentity>,
    by_identity: HashMap<FileIdentity, ParentEntry>,
}

impl ParentGraph {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert_metadata(&mut self, metadata: ItemMetadata) {
        let identity = FileIdentity::new(metadata.volume_id(), metadata.file_key());
        let parent = metadata
            .parent_file_key()
            .map(|file_key| FileIdentity::new(metadata.volume_id(), file_key));
        let name_id = self.names.intern(metadata.name());

        self.by_item_id.insert(metadata.item_id(), identity);
        self.by_identity
            .insert(identity, ParentEntry { name_id, parent });
    }

    pub fn reconstruct_path_by_item_id(
        &self,
        volumes: &VolumeTable,
        item_id: ItemId,
    ) -> Result<String, PathModelError> {
        let identity = self
            .by_item_id
            .get(&item_id)
            .copied()
            .ok_or(PathModelError::MissingItem(item_id))?;
        self.reconstruct_path_by_identity(volumes, identity)
    }

    pub fn reconstruct_path_by_identity(
        &self,
        volumes: &VolumeTable,
        identity: FileIdentity,
    ) -> Result<String, PathModelError> {
        let volume = volumes
            .get(identity.volume_id())
            .map_err(|_| PathModelError::MissingVolume(identity.volume_id()))?;

        if identity.file_key() == volume.root_file_key() {
            return Ok(volume.root_path());
        }

        let mut current = identity;
        let mut visited = HashSet::new();
        let mut components = Vec::new();

        loop {
            if current.file_key() == volume.root_file_key() {
                break;
            }

            if !visited.insert(current) {
                return Err(PathModelError::Cycle(current));
            }

            let entry = self
                .by_identity
                .get(&current)
                .ok_or(PathModelError::MissingIdentity(current))?;
            let name = self
                .names
                .get(entry.name_id)
                .map_err(|_| PathModelError::MissingName(current))?;
            if name.is_empty() {
                return Err(PathModelError::MissingName(current));
            }
            components.push(name);

            let parent = entry.parent.ok_or(PathModelError::MissingParent {
                child: current,
                parent: None,
            })?;
            if parent.file_key() != volume.root_file_key()
                && !self.by_identity.contains_key(&parent)
            {
                return Err(PathModelError::MissingParent {
                    child: current,
                    parent: Some(parent),
                });
            }
            current = parent;
        }

        components.reverse();
        let mut path = volume.root_path();
        path.push_str(&components.join("\\"));
        Ok(path)
    }
}

/// Parent graph and path reconstruction failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PathModelError {
    MissingItem(ItemId),
    MissingIdentity(FileIdentity),
    MissingParent {
        child: FileIdentity,
        parent: Option<FileIdentity>,
    },
    MissingName(FileIdentity),
    MissingVolume(VolumeId),
    Cycle(FileIdentity),
}

/// Durable journal position associated with a known volume identity.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalCheckpoint {
    volume_key: VolumeKey,
    journal_id: u64,
    next_usn: i64,
}

impl JournalCheckpoint {
    #[must_use]
    pub const fn new(volume_key: VolumeKey, journal_id: u64, next_usn: i64) -> Self {
        Self {
            volume_key,
            journal_id,
            next_usn,
        }
    }

    #[must_use]
    pub const fn volume_key(&self) -> &VolumeKey {
        &self.volume_key
    }

    #[must_use]
    pub const fn journal_id(&self) -> u64 {
        self.journal_id
    }

    #[must_use]
    pub const fn next_usn(&self) -> i64 {
        self.next_usn
    }
}

/// Reason a volume cannot be trusted for incremental replay.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum DirtyVolumeReason {
    UntrustedCheckpoint,
    RebuildRequired,
}

/// Volume state requiring rebuild or conservative reconciliation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirtyVolumeState {
    volume_key: VolumeKey,
    reason: DirtyVolumeReason,
    last_checkpoint: Option<JournalCheckpoint>,
}

impl DirtyVolumeState {
    #[must_use]
    pub const fn new(
        volume_key: VolumeKey,
        reason: DirtyVolumeReason,
        last_checkpoint: Option<JournalCheckpoint>,
    ) -> Self {
        Self {
            volume_key,
            reason,
            last_checkpoint,
        }
    }

    #[must_use]
    pub const fn volume_key(&self) -> &VolumeKey {
        &self.volume_key
    }

    #[must_use]
    pub const fn reason(&self) -> DirtyVolumeReason {
        self.reason
    }

    #[must_use]
    pub const fn last_checkpoint(&self) -> Option<&JournalCheckpoint> {
        self.last_checkpoint.as_ref()
    }
}

/// Version of the future project-owned snapshot schema.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SnapshotSchemaVersion(u16);

impl SnapshotSchemaVersion {
    #[must_use]
    pub const fn new(value: u16) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// Monotonic generation identifier for snapshots.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SnapshotGeneration(u64);

impl SnapshotGeneration {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Identity for one future snapshot layout.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SnapshotLayoutIdentity {
    schema_version: SnapshotSchemaVersion,
    generation: SnapshotGeneration,
}

impl SnapshotLayoutIdentity {
    #[must_use]
    pub const fn new(
        schema_version: SnapshotSchemaVersion,
        generation: SnapshotGeneration,
    ) -> Self {
        Self {
            schema_version,
            generation,
        }
    }

    #[must_use]
    pub const fn schema_version(self) -> SnapshotSchemaVersion {
        self.schema_version
    }

    #[must_use]
    pub const fn generation(self) -> SnapshotGeneration {
        self.generation
    }
}

/// Version of an individual snapshot segment's future project-owned format.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct SegmentFormatVersion(u16);

impl SegmentFormatVersion {
    #[must_use]
    pub const fn new(value: u16) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// Compatibility decision for a snapshot schema version before loading bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotSchemaCompatibility {
    Current,
    RequiresMigration {
        observed: SnapshotSchemaVersion,
        current: SnapshotSchemaVersion,
    },
    UnsupportedFuture {
        observed: SnapshotSchemaVersion,
        current: SnapshotSchemaVersion,
    },
    InvalidZero,
}

#[must_use]
pub fn decide_snapshot_schema_compatibility(
    observed: SnapshotSchemaVersion,
    current: SnapshotSchemaVersion,
) -> SnapshotSchemaCompatibility {
    if observed.get() == 0 || current.get() == 0 {
        return SnapshotSchemaCompatibility::InvalidZero;
    }

    if observed == current {
        SnapshotSchemaCompatibility::Current
    } else if observed < current {
        SnapshotSchemaCompatibility::RequiresMigration { observed, current }
    } else {
        SnapshotSchemaCompatibility::UnsupportedFuture { observed, current }
    }
}

/// One owned snapshot schema migration edge for future migration tests.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnapshotSchemaMigrationStep {
    from: SnapshotSchemaVersion,
    to: SnapshotSchemaVersion,
}

impl SnapshotSchemaMigrationStep {
    #[must_use]
    pub const fn new(from: SnapshotSchemaVersion, to: SnapshotSchemaVersion) -> Self {
        Self { from, to }
    }

    #[must_use]
    pub const fn from(self) -> SnapshotSchemaVersion {
        self.from
    }

    #[must_use]
    pub const fn to(self) -> SnapshotSchemaVersion {
        self.to
    }
}

/// Planned migration action for a snapshot schema before loading row bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SnapshotSchemaMigrationPlan {
    UseAsIs {
        schema_version: SnapshotSchemaVersion,
    },
    Apply {
        observed: SnapshotSchemaVersion,
        current: SnapshotSchemaVersion,
        steps: Vec<SnapshotSchemaMigrationStep>,
    },
    Rebuild {
        reason: SnapshotSchemaMigrationRebuildReason,
    },
}

/// Reason an on-disk snapshot cannot be migrated safely.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotSchemaMigrationRebuildReason {
    InvalidZero,
    UnsupportedFuture {
        observed: SnapshotSchemaVersion,
        current: SnapshotSchemaVersion,
    },
    MissingMigrationStep {
        from: SnapshotSchemaVersion,
        current: SnapshotSchemaVersion,
    },
    InvalidMigrationStep {
        from: SnapshotSchemaVersion,
        to: SnapshotSchemaVersion,
        current: SnapshotSchemaVersion,
    },
}

#[must_use]
pub fn plan_snapshot_schema_migration(
    observed: SnapshotSchemaVersion,
    current: SnapshotSchemaVersion,
    available_steps: &[SnapshotSchemaMigrationStep],
) -> SnapshotSchemaMigrationPlan {
    match decide_snapshot_schema_compatibility(observed, current) {
        SnapshotSchemaCompatibility::Current => SnapshotSchemaMigrationPlan::UseAsIs {
            schema_version: current,
        },
        SnapshotSchemaCompatibility::InvalidZero => SnapshotSchemaMigrationPlan::Rebuild {
            reason: SnapshotSchemaMigrationRebuildReason::InvalidZero,
        },
        SnapshotSchemaCompatibility::UnsupportedFuture { observed, current } => {
            SnapshotSchemaMigrationPlan::Rebuild {
                reason: SnapshotSchemaMigrationRebuildReason::UnsupportedFuture {
                    observed,
                    current,
                },
            }
        }
        SnapshotSchemaCompatibility::RequiresMigration { observed, current } => {
            let mut cursor = observed;
            let mut planned = Vec::new();
            while cursor < current {
                let Some(step) = available_steps.iter().find(|step| step.from() == cursor) else {
                    return SnapshotSchemaMigrationPlan::Rebuild {
                        reason: SnapshotSchemaMigrationRebuildReason::MissingMigrationStep {
                            from: cursor,
                            current,
                        },
                    };
                };
                if step.to() <= step.from() || step.to() > current {
                    return SnapshotSchemaMigrationPlan::Rebuild {
                        reason: SnapshotSchemaMigrationRebuildReason::InvalidMigrationStep {
                            from: step.from(),
                            to: step.to(),
                            current,
                        },
                    };
                }
                planned.push(*step);
                cursor = step.to();
            }

            SnapshotSchemaMigrationPlan::Apply {
                observed,
                current,
                steps: planned,
            }
        }
    }
}

/// Compatibility decision for a segment payload format version.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SegmentFormatCompatibility {
    Readable,
    UnsupportedFuture {
        observed: SegmentFormatVersion,
        current: SegmentFormatVersion,
    },
    InvalidZero,
}

#[must_use]
pub fn decide_segment_format_compatibility(
    observed: SegmentFormatVersion,
    current: SegmentFormatVersion,
) -> SegmentFormatCompatibility {
    if observed.get() == 0 || current.get() == 0 {
        return SegmentFormatCompatibility::InvalidZero;
    }

    if observed <= current {
        SegmentFormatCompatibility::Readable
    } else {
        SegmentFormatCompatibility::UnsupportedFuture { observed, current }
    }
}

/// Logical segment kinds expected in a complete snapshot manifest.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum SnapshotSegmentKind {
    Items,
    Names,
    Volumes,
    Metadata,
}

impl SnapshotSegmentKind {
    const REQUIRED: [Self; 4] = [Self::Items, Self::Names, Self::Volumes, Self::Metadata];

    #[must_use]
    pub const fn deterministic_order(self) -> u8 {
        match self {
            Self::Items => 0,
            Self::Names => 1,
            Self::Volumes => 2,
            Self::Metadata => 3,
        }
    }

    const fn byte_code(self) -> u8 {
        match self {
            Self::Items => 1,
            Self::Names => 2,
            Self::Volumes => 3,
            Self::Metadata => 4,
        }
    }

    const fn from_byte_code(value: u8) -> Option<Self> {
        match value {
            1 => Some(Self::Items),
            2 => Some(Self::Names),
            3 => Some(Self::Volumes),
            4 => Some(Self::Metadata),
            _ => None,
        }
    }
}

/// Format boundary for a single logical snapshot segment.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SnapshotSegmentDescriptor {
    kind: SnapshotSegmentKind,
    generation: SnapshotGeneration,
    format_version: SegmentFormatVersion,
}

impl SnapshotSegmentDescriptor {
    #[must_use]
    pub const fn new(
        kind: SnapshotSegmentKind,
        generation: SnapshotGeneration,
        format_version: SegmentFormatVersion,
    ) -> Self {
        Self {
            kind,
            generation,
            format_version,
        }
    }

    #[must_use]
    pub const fn kind(self) -> SnapshotSegmentKind {
        self.kind
    }

    #[must_use]
    pub const fn generation(self) -> SnapshotGeneration {
        self.generation
    }

    #[must_use]
    pub const fn format_version(self) -> SegmentFormatVersion {
        self.format_version
    }
}

/// Magic bytes for project-owned snapshot segment payload envelopes.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SnapshotSegmentMagic([u8; 8]);

impl SnapshotSegmentMagic {
    pub const CURRENT: Self = Self(*b"FFSEG001");

    #[must_use]
    pub const fn new(value: [u8; 8]) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn bytes(self) -> [u8; 8] {
        self.0
    }
}

/// Dependency-free checksum value for validating segment payload boundaries.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub struct SegmentPayloadChecksum(u64);

impl SegmentPayloadChecksum {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }

    #[must_use]
    pub fn from_bytes(bytes: &[u8]) -> Self {
        const FNV_OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
        Self(FNV_OFFSET_BASIS).extend(bytes)
    }

    /// Continue the same checksum across successive chunks of a stream.
    #[must_use]
    pub fn extend(self, bytes: &[u8]) -> Self {
        const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

        let mut hash = self.0;
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(FNV_PRIME);
        }

        Self(hash)
    }
}

/// Pure payload envelope for a future serialized snapshot segment.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnapshotSegmentPayloadEnvelope {
    magic: SnapshotSegmentMagic,
    descriptor: SnapshotSegmentDescriptor,
    byte_len: u64,
    checksum: SegmentPayloadChecksum,
}

impl SnapshotSegmentPayloadEnvelope {
    #[must_use]
    pub const fn new(
        magic: SnapshotSegmentMagic,
        descriptor: SnapshotSegmentDescriptor,
        byte_len: u64,
        checksum: SegmentPayloadChecksum,
    ) -> Self {
        Self {
            magic,
            descriptor,
            byte_len,
            checksum,
        }
    }

    #[must_use]
    pub fn from_payload(descriptor: SnapshotSegmentDescriptor, payload: &[u8]) -> Self {
        Self {
            magic: SnapshotSegmentMagic::CURRENT,
            descriptor,
            byte_len: payload.len() as u64,
            checksum: SegmentPayloadChecksum::from_bytes(payload),
        }
    }

    #[must_use]
    pub const fn magic(self) -> SnapshotSegmentMagic {
        self.magic
    }

    #[must_use]
    pub const fn descriptor(self) -> SnapshotSegmentDescriptor {
        self.descriptor
    }

    #[must_use]
    pub const fn byte_len(self) -> u64 {
        self.byte_len
    }

    #[must_use]
    pub const fn checksum(self) -> SegmentPayloadChecksum {
        self.checksum
    }

    pub fn validate_payload(self, payload: &[u8]) -> Result<(), SegmentPayloadValidationError> {
        if self.magic != SnapshotSegmentMagic::CURRENT {
            return Err(SegmentPayloadValidationError::UnsupportedMagic {
                expected: SnapshotSegmentMagic::CURRENT,
                actual: self.magic,
            });
        }

        let actual_len = payload.len() as u64;
        if self.byte_len != actual_len {
            return Err(SegmentPayloadValidationError::ByteLengthMismatch {
                expected: self.byte_len,
                actual: actual_len,
            });
        }

        let actual_checksum = SegmentPayloadChecksum::from_bytes(payload);
        if self.checksum != actual_checksum {
            return Err(SegmentPayloadValidationError::ChecksumMismatch {
                expected: self.checksum,
                actual: actual_checksum,
            });
        }

        Ok(())
    }
}

/// Segment payload envelope validation failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SegmentPayloadValidationError {
    UnsupportedMagic {
        expected: SnapshotSegmentMagic,
        actual: SnapshotSegmentMagic,
    },
    ByteLengthMismatch {
        expected: u64,
        actual: u64,
    },
    ChecksumMismatch {
        expected: SegmentPayloadChecksum,
        actual: SegmentPayloadChecksum,
    },
}

/// Fixed byte length of a project-owned snapshot segment header.
pub const SNAPSHOT_SEGMENT_BYTE_HEADER_LEN: usize = 8 + 1 + 2 + 8 + 8 + 8;

/// Borrowed view of a decoded snapshot segment byte buffer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct BorrowedSnapshotSegmentBytes<'a> {
    envelope: SnapshotSegmentPayloadEnvelope,
    payload: &'a [u8],
}

impl<'a> BorrowedSnapshotSegmentBytes<'a> {
    #[must_use]
    pub const fn envelope(self) -> SnapshotSegmentPayloadEnvelope {
        self.envelope
    }

    #[must_use]
    pub const fn payload(self) -> &'a [u8] {
        self.payload
    }
}

/// Encode one segment descriptor and payload into an owned in-memory byte buffer.
#[must_use]
pub fn encode_snapshot_segment_bytes(
    descriptor: SnapshotSegmentDescriptor,
    payload: &[u8],
) -> Vec<u8> {
    let envelope = SnapshotSegmentPayloadEnvelope::from_payload(descriptor, payload);
    let mut bytes = Vec::with_capacity(SNAPSHOT_SEGMENT_BYTE_HEADER_LEN + payload.len());

    bytes.extend_from_slice(&envelope.magic().bytes());
    bytes.push(descriptor.kind().byte_code());
    bytes.extend_from_slice(&descriptor.format_version().get().to_le_bytes());
    bytes.extend_from_slice(&descriptor.generation().get().to_le_bytes());
    bytes.extend_from_slice(&envelope.byte_len().to_le_bytes());
    bytes.extend_from_slice(&envelope.checksum().get().to_le_bytes());
    bytes.extend_from_slice(payload);

    bytes
}

/// Decode and validate one borrowed in-memory segment byte buffer.
pub fn decode_snapshot_segment_bytes(
    bytes: &[u8],
) -> Result<BorrowedSnapshotSegmentBytes<'_>, SnapshotSegmentByteDecodeError> {
    if bytes.len() < SNAPSHOT_SEGMENT_BYTE_HEADER_LEN {
        return Err(SnapshotSegmentByteDecodeError::HeaderTooShort {
            expected: SNAPSHOT_SEGMENT_BYTE_HEADER_LEN,
            actual: bytes.len(),
        });
    }

    let mut magic = [0_u8; 8];
    magic.copy_from_slice(&bytes[0..8]);

    let kind_code = bytes[8];
    let kind = SnapshotSegmentKind::from_byte_code(kind_code).ok_or(
        SnapshotSegmentByteDecodeError::UnknownSegmentKind(kind_code),
    )?;

    let format_version = u16::from_le_bytes(bytes[9..11].try_into().expect("fixed header range"));
    if format_version == 0 {
        return Err(SnapshotSegmentByteDecodeError::ZeroSegmentFormatVersion(
            kind,
        ));
    }

    let generation = u64::from_le_bytes(bytes[11..19].try_into().expect("fixed header range"));
    let byte_len = u64::from_le_bytes(bytes[19..27].try_into().expect("fixed header range"));
    let checksum = u64::from_le_bytes(bytes[27..35].try_into().expect("fixed header range"));
    let descriptor = SnapshotSegmentDescriptor::new(
        kind,
        SnapshotGeneration::new(generation),
        SegmentFormatVersion::new(format_version),
    );
    let envelope = SnapshotSegmentPayloadEnvelope::new(
        SnapshotSegmentMagic::new(magic),
        descriptor,
        byte_len,
        SegmentPayloadChecksum::new(checksum),
    );
    let payload = &bytes[SNAPSHOT_SEGMENT_BYTE_HEADER_LEN..];

    envelope
        .validate_payload(payload)
        .map_err(SnapshotSegmentByteDecodeError::InvalidPayload)?;

    Ok(BorrowedSnapshotSegmentBytes { envelope, payload })
}

/// Segment byte parsing or validation failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotSegmentByteDecodeError {
    HeaderTooShort { expected: usize, actual: usize },
    UnknownSegmentKind(u8),
    ZeroSegmentFormatVersion(SnapshotSegmentKind),
    InvalidPayload(SegmentPayloadValidationError),
}

/// Owned bytes for one assembled in-memory snapshot segment.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct OwnedSnapshotSegmentBytes {
    descriptor: SnapshotSegmentDescriptor,
    bytes: Vec<u8>,
}

impl OwnedSnapshotSegmentBytes {
    #[must_use]
    pub fn new(descriptor: SnapshotSegmentDescriptor, bytes: Vec<u8>) -> Self {
        Self { descriptor, bytes }
    }

    #[must_use]
    pub const fn descriptor(&self) -> SnapshotSegmentDescriptor {
        self.descriptor
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Complete in-memory snapshot segment set for the current pure model boundary.
///
/// Items carry dense durable identity rows. Names, volumes, and metadata carry
/// their distinct row payload formats.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotSegmentSet {
    generation: SnapshotGeneration,
    format_version: SegmentFormatVersion,
    segments: Vec<OwnedSnapshotSegmentBytes>,
}

impl SnapshotSegmentSet {
    #[must_use]
    pub const fn generation(&self) -> SnapshotGeneration {
        self.generation
    }

    #[must_use]
    pub const fn format_version(&self) -> SegmentFormatVersion {
        self.format_version
    }

    #[must_use]
    pub fn segments(&self) -> &[OwnedSnapshotSegmentBytes] {
        &self.segments
    }

    #[must_use]
    pub fn segment(&self, kind: SnapshotSegmentKind) -> Option<&OwnedSnapshotSegmentBytes> {
        self.segments
            .iter()
            .find(|segment| segment.descriptor().kind() == kind)
    }
}

/// Decoded owned rows from a borrowed in-memory snapshot segment set.
#[derive(Clone, Debug)]
pub struct DecodedSnapshotSegmentSet {
    generation: SnapshotGeneration,
    format_version: SegmentFormatVersion,
    item_rows: Vec<ItemRecord>,
    names: NameTable,
    volumes: VolumeTable,
    metadata_rows: Vec<ItemMetadata>,
}

impl DecodedSnapshotSegmentSet {
    #[must_use]
    pub const fn generation(&self) -> SnapshotGeneration {
        self.generation
    }

    #[must_use]
    pub const fn format_version(&self) -> SegmentFormatVersion {
        self.format_version
    }

    #[must_use]
    pub const fn names(&self) -> &NameTable {
        &self.names
    }

    #[must_use]
    pub const fn volumes(&self) -> &VolumeTable {
        &self.volumes
    }

    #[must_use]
    pub fn item_rows(&self) -> &[ItemRecord] {
        &self.item_rows
    }

    #[must_use]
    pub fn metadata_rows(&self) -> &[ItemMetadata] {
        &self.metadata_rows
    }
}

/// Segment set assembly failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotSegmentSetEncodeError {
    ItemRows(ItemSegmentEncodeError),
    MetadataRows(MetadataSegmentEncodeError),
}

/// Borrowed segment set decoding or validation failures.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SnapshotSegmentSetDecodeError {
    SegmentBytes(SnapshotSegmentByteDecodeError),
    MissingRequiredSegment(SnapshotSegmentKind),
    DuplicateSegment(SnapshotSegmentKind),
    GenerationMismatch {
        kind: SnapshotSegmentKind,
        expected: SnapshotGeneration,
        actual: SnapshotGeneration,
    },
    FormatVersionMismatch {
        kind: SnapshotSegmentKind,
        expected: SegmentFormatVersion,
        actual: SegmentFormatVersion,
    },
    ItemRows(ItemSegmentDecodeError),
    NameRows(NameTableSegmentDecodeError),
    VolumeRows(VolumeTableSegmentDecodeError),
    MetadataRows(MetadataSegmentDecodeError),
}

/// Assemble a complete snapshot segment set in memory.
pub fn encode_snapshot_segment_set(
    generation: SnapshotGeneration,
    format_version: SegmentFormatVersion,
    item_rows: &[ItemRecord],
    names: &NameTable,
    volumes: &VolumeTable,
    metadata_rows: &[ItemMetadata],
) -> Result<SnapshotSegmentSet, SnapshotSegmentSetEncodeError> {
    let items_payload =
        encode_item_segment_rows(item_rows).map_err(SnapshotSegmentSetEncodeError::ItemRows)?;
    let names_payload = encode_name_table_segment_rows(names);
    let volumes_payload = encode_volume_table_segment_rows(volumes);
    let metadata_payload = encode_metadata_segment_rows(metadata_rows)
        .map_err(SnapshotSegmentSetEncodeError::MetadataRows)?;

    let payloads = [
        (SnapshotSegmentKind::Items, items_payload),
        (SnapshotSegmentKind::Names, names_payload),
        (SnapshotSegmentKind::Volumes, volumes_payload),
        (SnapshotSegmentKind::Metadata, metadata_payload),
    ];
    let segments = payloads
        .into_iter()
        .map(|(kind, payload)| {
            let descriptor = SnapshotSegmentDescriptor::new(kind, generation, format_version);
            OwnedSnapshotSegmentBytes::new(
                descriptor,
                encode_snapshot_segment_bytes(descriptor, &payload),
            )
        })
        .collect();

    Ok(SnapshotSegmentSet {
        generation,
        format_version,
        segments,
    })
}

/// Decode and validate a complete borrowed in-memory snapshot segment set.
pub fn decode_snapshot_segment_set<'a, I>(
    segments: I,
    expected_generation: SnapshotGeneration,
    expected_format_version: SegmentFormatVersion,
) -> Result<DecodedSnapshotSegmentSet, SnapshotSegmentSetDecodeError>
where
    I: IntoIterator<Item = &'a [u8]>,
{
    let mut items = None;
    let mut names = None;
    let mut volumes = None;
    let mut metadata = None;

    for segment_bytes in segments {
        let segment = decode_snapshot_segment_bytes(segment_bytes)
            .map_err(SnapshotSegmentSetDecodeError::SegmentBytes)?;
        let descriptor = segment.envelope().descriptor();
        let kind = descriptor.kind();

        if descriptor.generation() != expected_generation {
            return Err(SnapshotSegmentSetDecodeError::GenerationMismatch {
                kind,
                expected: expected_generation,
                actual: descriptor.generation(),
            });
        }
        if descriptor.format_version() != expected_format_version {
            return Err(SnapshotSegmentSetDecodeError::FormatVersionMismatch {
                kind,
                expected: expected_format_version,
                actual: descriptor.format_version(),
            });
        }

        match kind {
            SnapshotSegmentKind::Items => insert_borrowed_segment(&mut items, segment)?,
            SnapshotSegmentKind::Names => insert_borrowed_segment(&mut names, segment)?,
            SnapshotSegmentKind::Volumes => insert_borrowed_segment(&mut volumes, segment)?,
            SnapshotSegmentKind::Metadata => insert_borrowed_segment(&mut metadata, segment)?,
        }
    }

    let items = required_borrowed_segment(items, SnapshotSegmentKind::Items)?;
    let names = required_borrowed_segment(names, SnapshotSegmentKind::Names)?;
    let volumes = required_borrowed_segment(volumes, SnapshotSegmentKind::Volumes)?;
    let metadata = required_borrowed_segment(metadata, SnapshotSegmentKind::Metadata)?;

    Ok(DecodedSnapshotSegmentSet {
        generation: expected_generation,
        format_version: expected_format_version,
        item_rows: decode_item_segment_rows(items.payload())
            .map_err(SnapshotSegmentSetDecodeError::ItemRows)?,
        names: decode_name_table_segment_rows(names.payload())
            .map_err(SnapshotSegmentSetDecodeError::NameRows)?,
        volumes: decode_volume_table_segment_rows(volumes.payload())
            .map_err(SnapshotSegmentSetDecodeError::VolumeRows)?,
        metadata_rows: decode_metadata_segment_rows(metadata.payload())
            .map_err(SnapshotSegmentSetDecodeError::MetadataRows)?,
    })
}

fn insert_borrowed_segment<'a>(
    slot: &mut Option<BorrowedSnapshotSegmentBytes<'a>>,
    segment: BorrowedSnapshotSegmentBytes<'a>,
) -> Result<(), SnapshotSegmentSetDecodeError> {
    let kind = segment.envelope().descriptor().kind();
    if slot.replace(segment).is_some() {
        return Err(SnapshotSegmentSetDecodeError::DuplicateSegment(kind));
    }

    Ok(())
}

fn required_borrowed_segment<'a>(
    segment: Option<BorrowedSnapshotSegmentBytes<'a>>,
    kind: SnapshotSegmentKind,
) -> Result<BorrowedSnapshotSegmentBytes<'a>, SnapshotSegmentSetDecodeError> {
    segment.ok_or(SnapshotSegmentSetDecodeError::MissingRequiredSegment(kind))
}

/// Fixed byte length of the name-table segment row-count prefix.
pub const NAME_TABLE_SEGMENT_ROW_COUNT_LEN: usize = 4;

/// Fixed byte length of one name-table row header before UTF-8 name bytes.
pub const NAME_TABLE_SEGMENT_ROW_HEADER_LEN: usize = 4 + 4;

/// Encode name-table rows into deterministic segment content bytes.
///
/// The returned payload contains no segment envelope. It is intended to be
/// wrapped by `encode_snapshot_segment_bytes` when a full segment buffer is
/// needed.
#[must_use]
pub fn encode_name_table_segment_rows(names: &NameTable) -> Vec<u8> {
    let row_count: u32 = names
        .names
        .len()
        .try_into()
        .expect("name table row count must fit in u32");
    let byte_len = NAME_TABLE_SEGMENT_ROW_COUNT_LEN
        + names
            .names
            .iter()
            .map(|name| NAME_TABLE_SEGMENT_ROW_HEADER_LEN + name.len())
            .sum::<usize>();
    let mut bytes = Vec::with_capacity(byte_len);

    bytes.extend_from_slice(&row_count.to_le_bytes());
    for (index, name) in names.names.iter().enumerate() {
        let name_id: u32 = (index + 1)
            .try_into()
            .expect("name table row id must fit in u32");
        let name_len: u32 = name
            .len()
            .try_into()
            .expect("name table row byte length must fit in u32");

        bytes.extend_from_slice(&name_id.to_le_bytes());
        bytes.extend_from_slice(&name_len.to_le_bytes());
        bytes.extend_from_slice(name.as_bytes());
    }

    bytes
}

/// Decode name-table rows from deterministic segment content bytes.
pub fn decode_name_table_segment_rows(
    bytes: &[u8],
) -> Result<NameTable, NameTableSegmentDecodeError> {
    if bytes.len() < NAME_TABLE_SEGMENT_ROW_COUNT_LEN {
        return Err(NameTableSegmentDecodeError::HeaderTooShort {
            expected: NAME_TABLE_SEGMENT_ROW_COUNT_LEN,
            actual: bytes.len(),
        });
    }

    let row_count = read_name_table_u32(bytes, 0, 0)? as usize;
    let mut offset = NAME_TABLE_SEGMENT_ROW_COUNT_LEN;
    let mut names = NameTable::new();

    for row_index in 0..row_count {
        let expected = NameId::new(
            (row_index + 1)
                .try_into()
                .expect("decoded name table row id must fit in u32"),
        );
        if bytes.len().saturating_sub(offset) < NAME_TABLE_SEGMENT_ROW_HEADER_LEN {
            return Err(NameTableSegmentDecodeError::RowHeaderTooShort {
                name_id: expected,
                expected: NAME_TABLE_SEGMENT_ROW_HEADER_LEN,
                actual: bytes.len().saturating_sub(offset),
            });
        }

        let actual = NameId::new(read_name_table_u32(bytes, offset, expected.get())?);
        offset += 4;
        if actual != expected {
            return Err(NameTableSegmentDecodeError::NonSequentialNameId { expected, actual });
        }

        let name_len = read_name_table_u32(bytes, offset, expected.get())? as usize;
        offset += 4;
        let remaining = bytes.len().saturating_sub(offset);
        if remaining < name_len {
            return Err(NameTableSegmentDecodeError::TruncatedName {
                name_id: expected,
                expected: name_len,
                actual: remaining,
            });
        }

        let name_bytes = &bytes[offset..offset + name_len];
        let name = std::str::from_utf8(name_bytes)
            .map_err(|_| NameTableSegmentDecodeError::InvalidUtf8(expected))?;
        let interned = names.intern(name);
        if interned != expected {
            return Err(NameTableSegmentDecodeError::DuplicateName {
                name_id: expected,
                existing: interned,
            });
        }
        offset += name_len;
    }

    if offset != bytes.len() {
        return Err(NameTableSegmentDecodeError::TrailingBytes {
            expected_end: offset,
            actual_len: bytes.len(),
        });
    }

    Ok(names)
}

fn read_name_table_u32(
    bytes: &[u8],
    offset: usize,
    name_id_for_error: u32,
) -> Result<u32, NameTableSegmentDecodeError> {
    let end = offset + 4;
    let value = bytes
        .get(offset..end)
        .ok_or(NameTableSegmentDecodeError::RowHeaderTooShort {
            name_id: NameId::new(name_id_for_error),
            expected: 4,
            actual: bytes.len().saturating_sub(offset),
        })?;
    Ok(u32::from_le_bytes(
        value.try_into().expect("fixed u32 byte range"),
    ))
}

/// Name-table segment content parsing or validation failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NameTableSegmentDecodeError {
    HeaderTooShort {
        expected: usize,
        actual: usize,
    },
    RowHeaderTooShort {
        name_id: NameId,
        expected: usize,
        actual: usize,
    },
    NonSequentialNameId {
        expected: NameId,
        actual: NameId,
    },
    TruncatedName {
        name_id: NameId,
        expected: usize,
        actual: usize,
    },
    InvalidUtf8(NameId),
    DuplicateName {
        name_id: NameId,
        existing: NameId,
    },
    TrailingBytes {
        expected_end: usize,
        actual_len: usize,
    },
}

/// Fixed byte length of the volume-table segment row-count prefix.
pub const VOLUME_TABLE_SEGMENT_ROW_COUNT_LEN: usize = 4;

/// Fixed byte length of one volume-table row header before variable fields.
pub const VOLUME_TABLE_SEGMENT_ROW_HEADER_LEN: usize = 4 + 4 + 4 + 1;

const FILE_KEY_TAG_NTFS64: u8 = 1;
const FILE_KEY_TAG_REFS128: u8 = 2;
const FILE_KEY_TAG_FILE_ID_128: u8 = 3;

/// Encode volume-table rows into deterministic segment content bytes.
///
/// The returned payload contains no segment envelope. It is intended to be
/// wrapped by `encode_snapshot_segment_bytes` when a full segment buffer is
/// needed.
#[must_use]
pub fn encode_volume_table_segment_rows(volumes: &VolumeTable) -> Vec<u8> {
    let row_count: u32 = volumes
        .records
        .len()
        .try_into()
        .expect("volume table row count must fit in u32");
    let byte_len = VOLUME_TABLE_SEGMENT_ROW_COUNT_LEN
        + volumes
            .records
            .iter()
            .map(|record| {
                VOLUME_TABLE_SEGMENT_ROW_HEADER_LEN
                    + record.key().as_str().len()
                    + record.root_path_prefix().len()
                    + file_key_byte_len(record.root_file_key())
            })
            .sum::<usize>();
    let mut bytes = Vec::with_capacity(byte_len);

    bytes.extend_from_slice(&row_count.to_le_bytes());
    for (index, record) in volumes.records.iter().enumerate() {
        let volume_id: u32 = (index + 1)
            .try_into()
            .expect("volume table row id must fit in u32");
        let volume_key_len: u32 = record
            .key()
            .as_str()
            .len()
            .try_into()
            .expect("volume key byte length must fit in u32");
        let root_path_prefix_len: u32 = record
            .root_path_prefix()
            .len()
            .try_into()
            .expect("root path prefix byte length must fit in u32");

        bytes.extend_from_slice(&volume_id.to_le_bytes());
        bytes.extend_from_slice(&volume_key_len.to_le_bytes());
        bytes.extend_from_slice(&root_path_prefix_len.to_le_bytes());
        bytes.push(file_key_tag(record.root_file_key()));
        bytes.extend_from_slice(record.key().as_str().as_bytes());
        bytes.extend_from_slice(record.root_path_prefix().as_bytes());
        write_file_key_bytes(record.root_file_key(), &mut bytes);
    }

    bytes
}

/// Decode volume-table rows from deterministic segment content bytes.
pub fn decode_volume_table_segment_rows(
    bytes: &[u8],
) -> Result<VolumeTable, VolumeTableSegmentDecodeError> {
    if bytes.len() < VOLUME_TABLE_SEGMENT_ROW_COUNT_LEN {
        return Err(VolumeTableSegmentDecodeError::HeaderTooShort {
            expected: VOLUME_TABLE_SEGMENT_ROW_COUNT_LEN,
            actual: bytes.len(),
        });
    }

    let row_count = u32::from_le_bytes(bytes[0..4].try_into().expect("fixed u32 byte range"));
    let mut offset = VOLUME_TABLE_SEGMENT_ROW_COUNT_LEN;
    let mut volumes = VolumeTable::new();

    for row_index in 0..row_count as usize {
        let expected = VolumeId::new(
            (row_index + 1)
                .try_into()
                .expect("decoded volume table row id must fit in u32"),
        );
        if bytes.len().saturating_sub(offset) < VOLUME_TABLE_SEGMENT_ROW_HEADER_LEN {
            return Err(VolumeTableSegmentDecodeError::RowHeaderTooShort {
                volume_id: expected,
                expected: VOLUME_TABLE_SEGMENT_ROW_HEADER_LEN,
                actual: bytes.len().saturating_sub(offset),
            });
        }

        let actual = VolumeId::new(read_volume_row_u32(bytes, offset));
        offset += 4;
        if actual != expected {
            return Err(VolumeTableSegmentDecodeError::NonSequentialVolumeId { expected, actual });
        }

        let volume_key_len = read_volume_row_u32(bytes, offset) as usize;
        offset += 4;
        let root_path_prefix_len = read_volume_row_u32(bytes, offset) as usize;
        offset += 4;
        let tag = bytes[offset];
        offset += 1;

        if file_key_len_for_tag(tag).is_none() {
            return Err(VolumeTableSegmentDecodeError::UnknownFileKeyTag {
                volume_id: expected,
                tag,
            });
        }

        let volume_key_bytes =
            read_volume_variable_field(bytes, offset, expected, volume_key_len, true)?;
        offset += volume_key_len;
        let volume_key = std::str::from_utf8(volume_key_bytes)
            .map_err(|_| VolumeTableSegmentDecodeError::InvalidUtf8VolumeKey(expected))?;

        let root_path_prefix_bytes =
            read_volume_variable_field(bytes, offset, expected, root_path_prefix_len, false)?;
        offset += root_path_prefix_len;
        let root_path_prefix = std::str::from_utf8(root_path_prefix_bytes)
            .map_err(|_| VolumeTableSegmentDecodeError::InvalidUtf8RootPathPrefix(expected))?;

        let (root_file_key, file_key_len) = read_file_key_bytes(bytes, offset, expected, tag)?;
        offset += file_key_len;

        let interned = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new(volume_key),
                root_path_prefix,
                root_file_key,
            ))
            .expect("volume table decode inserts owned rows");
        if interned != expected {
            return Err(VolumeTableSegmentDecodeError::DuplicateVolumeKey {
                volume_id: expected,
                existing: interned,
            });
        }
    }

    if offset != bytes.len() {
        return Err(VolumeTableSegmentDecodeError::TrailingBytes {
            expected_end: offset,
            actual_len: bytes.len(),
        });
    }

    Ok(volumes)
}

const fn file_key_tag(file_key: FileKey) -> u8 {
    match file_key {
        FileKey::Ntfs64(_) => FILE_KEY_TAG_NTFS64,
        FileKey::Refs128(_) => FILE_KEY_TAG_REFS128,
        FileKey::FileId128(_) => FILE_KEY_TAG_FILE_ID_128,
    }
}

const fn file_key_byte_len(file_key: FileKey) -> usize {
    match file_key {
        FileKey::Ntfs64(_) => 8,
        FileKey::Refs128(_) | FileKey::FileId128(_) => 16,
    }
}

const fn file_key_len_for_tag(tag: u8) -> Option<usize> {
    match tag {
        FILE_KEY_TAG_NTFS64 => Some(8),
        FILE_KEY_TAG_REFS128 | FILE_KEY_TAG_FILE_ID_128 => Some(16),
        _ => None,
    }
}

fn write_file_key_bytes(file_key: FileKey, bytes: &mut Vec<u8>) {
    match file_key {
        FileKey::Ntfs64(value) => bytes.extend_from_slice(&value.to_le_bytes()),
        FileKey::Refs128(value) => bytes.extend_from_slice(&value.to_le_bytes()),
        FileKey::FileId128(value) => bytes.extend_from_slice(&value),
    }
}

fn read_volume_row_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("fixed u32 byte range"),
    )
}

fn read_volume_variable_field(
    bytes: &[u8],
    offset: usize,
    volume_id: VolumeId,
    expected_len: usize,
    is_volume_key: bool,
) -> Result<&[u8], VolumeTableSegmentDecodeError> {
    let actual = bytes.len().saturating_sub(offset);
    if actual < expected_len {
        return if is_volume_key {
            Err(VolumeTableSegmentDecodeError::TruncatedVolumeKey {
                volume_id,
                expected: expected_len,
                actual,
            })
        } else {
            Err(VolumeTableSegmentDecodeError::TruncatedRootPathPrefix {
                volume_id,
                expected: expected_len,
                actual,
            })
        };
    }

    Ok(&bytes[offset..offset + expected_len])
}

fn read_file_key_bytes(
    bytes: &[u8],
    offset: usize,
    volume_id: VolumeId,
    tag: u8,
) -> Result<(FileKey, usize), VolumeTableSegmentDecodeError> {
    let expected = file_key_len_for_tag(tag)
        .ok_or(VolumeTableSegmentDecodeError::UnknownFileKeyTag { volume_id, tag })?;
    let actual = bytes.len().saturating_sub(offset);
    if actual < expected {
        return Err(VolumeTableSegmentDecodeError::TruncatedFileKey {
            volume_id,
            tag,
            expected,
            actual,
        });
    }

    let file_key = match tag {
        FILE_KEY_TAG_NTFS64 => FileKey::Ntfs64(u64::from_le_bytes(
            bytes[offset..offset + 8]
                .try_into()
                .expect("fixed u64 byte range"),
        )),
        FILE_KEY_TAG_REFS128 => FileKey::Refs128(u128::from_le_bytes(
            bytes[offset..offset + 16]
                .try_into()
                .expect("fixed u128 byte range"),
        )),
        FILE_KEY_TAG_FILE_ID_128 => FileKey::FileId128(
            bytes[offset..offset + 16]
                .try_into()
                .expect("fixed 128-bit file id byte range"),
        ),
        _ => unreachable!("unknown file key tags are rejected before decoding"),
    };

    Ok((file_key, expected))
}

/// Volume-table segment content parsing or validation failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VolumeTableSegmentDecodeError {
    HeaderTooShort {
        expected: usize,
        actual: usize,
    },
    RowHeaderTooShort {
        volume_id: VolumeId,
        expected: usize,
        actual: usize,
    },
    NonSequentialVolumeId {
        expected: VolumeId,
        actual: VolumeId,
    },
    TruncatedVolumeKey {
        volume_id: VolumeId,
        expected: usize,
        actual: usize,
    },
    InvalidUtf8VolumeKey(VolumeId),
    TruncatedRootPathPrefix {
        volume_id: VolumeId,
        expected: usize,
        actual: usize,
    },
    InvalidUtf8RootPathPrefix(VolumeId),
    UnknownFileKeyTag {
        volume_id: VolumeId,
        tag: u8,
    },
    TruncatedFileKey {
        volume_id: VolumeId,
        tag: u8,
        expected: usize,
        actual: usize,
    },
    DuplicateVolumeKey {
        volume_id: VolumeId,
        existing: VolumeId,
    },
    TrailingBytes {
        expected_end: usize,
        actual_len: usize,
    },
}

/// Fixed byte length of the item segment row-count prefix.
pub const ITEM_SEGMENT_ROW_COUNT_LEN: usize = 4;

/// Fixed byte length of one item row header before file-key bytes.
pub const ITEM_SEGMENT_ROW_HEADER_LEN: usize = 8 + 4 + 1;

/// Encode item identity rows into deterministic segment content bytes.
///
/// The returned payload contains no segment envelope. It is intended to be
/// wrapped by `encode_snapshot_segment_bytes` when a full segment buffer is
/// needed. Rows must form dense `ItemId` values starting at 1; unordered input
/// is sorted by `ItemId` before encoding.
pub fn encode_item_segment_rows(rows: &[ItemRecord]) -> Result<Vec<u8>, ItemSegmentEncodeError> {
    let mut ordered = rows.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|row| row.item_id());

    let mut identities = HashMap::with_capacity(ordered.len());
    for (index, row) in ordered.iter().enumerate() {
        let expected = ItemId::new((index + 1).try_into().expect("item row id must fit in u64"));
        if row.item_id() != expected {
            return Err(ItemSegmentEncodeError::NonSequentialItemId {
                expected,
                actual: row.item_id(),
            });
        }
        if let Some(existing) = identities.insert(row.identity(), row.item_id()) {
            return Err(ItemSegmentEncodeError::DuplicateFileIdentity {
                item_id: row.item_id(),
                existing,
                identity: row.identity(),
            });
        }
    }

    let row_count: u32 = ordered
        .len()
        .try_into()
        .expect("item row count must fit in u32");
    let byte_len = ITEM_SEGMENT_ROW_COUNT_LEN
        + ordered
            .iter()
            .map(|row| ITEM_SEGMENT_ROW_HEADER_LEN + file_key_byte_len(row.identity().file_key()))
            .sum::<usize>();
    let mut bytes = Vec::with_capacity(byte_len);

    bytes.extend_from_slice(&row_count.to_le_bytes());
    for row in ordered {
        let identity = row.identity();
        bytes.extend_from_slice(&row.item_id().get().to_le_bytes());
        bytes.extend_from_slice(&identity.volume_id().get().to_le_bytes());
        bytes.push(file_key_tag(identity.file_key()));
        write_file_key_bytes(identity.file_key(), &mut bytes);
    }

    Ok(bytes)
}

/// Decode item identity rows from deterministic segment content bytes.
pub fn decode_item_segment_rows(bytes: &[u8]) -> Result<Vec<ItemRecord>, ItemSegmentDecodeError> {
    if bytes.len() < ITEM_SEGMENT_ROW_COUNT_LEN {
        return Err(ItemSegmentDecodeError::HeaderTooShort {
            expected: ITEM_SEGMENT_ROW_COUNT_LEN,
            actual: bytes.len(),
        });
    }

    let row_count = u32::from_le_bytes(bytes[0..4].try_into().expect("fixed u32 byte range"));
    let mut offset = ITEM_SEGMENT_ROW_COUNT_LEN;
    let mut rows = Vec::with_capacity(row_count as usize);
    let mut identities = HashMap::with_capacity(row_count as usize);

    for row_index in 0..row_count as usize {
        let expected = ItemId::new(
            (row_index + 1)
                .try_into()
                .expect("decoded item row id must fit in u64"),
        );
        if bytes.len().saturating_sub(offset) < ITEM_SEGMENT_ROW_HEADER_LEN {
            return Err(ItemSegmentDecodeError::RowHeaderTooShort {
                item_id: expected,
                expected: ITEM_SEGMENT_ROW_HEADER_LEN,
                actual: bytes.len().saturating_sub(offset),
            });
        }

        let item_id = ItemId::new(read_item_row_u64(bytes, offset));
        offset += 8;
        if item_id != expected {
            return Err(ItemSegmentDecodeError::NonSequentialItemId {
                expected,
                actual: item_id,
            });
        }

        let volume_id = VolumeId::new(read_item_row_u32(bytes, offset));
        offset += 4;
        let file_key_tag = bytes[offset];
        offset += 1;

        if file_key_len_for_tag(file_key_tag).is_none() {
            return Err(ItemSegmentDecodeError::UnknownFileKeyTag {
                item_id,
                tag: file_key_tag,
            });
        }

        let (file_key, file_key_len) =
            read_item_file_key_bytes(bytes, offset, item_id, file_key_tag)?;
        offset += file_key_len;
        let identity = FileIdentity::new(volume_id, file_key);
        if let Some(existing) = identities.insert(identity, item_id) {
            return Err(ItemSegmentDecodeError::DuplicateFileIdentity {
                item_id,
                existing,
                identity,
            });
        }
        rows.push(ItemRecord::new(item_id, identity));
    }

    if offset != bytes.len() {
        return Err(ItemSegmentDecodeError::TrailingBytes {
            expected_end: offset,
            actual_len: bytes.len(),
        });
    }

    Ok(rows)
}

fn read_item_row_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("fixed u32 byte range"),
    )
}

fn read_item_row_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(
        bytes[offset..offset + 8]
            .try_into()
            .expect("fixed u64 byte range"),
    )
}

fn read_item_file_key_bytes(
    bytes: &[u8],
    offset: usize,
    item_id: ItemId,
    tag: u8,
) -> Result<(FileKey, usize), ItemSegmentDecodeError> {
    let expected = file_key_len_for_tag(tag)
        .ok_or(ItemSegmentDecodeError::UnknownFileKeyTag { item_id, tag })?;
    let actual = bytes.len().saturating_sub(offset);
    if actual < expected {
        return Err(ItemSegmentDecodeError::TruncatedFileKey {
            item_id,
            tag,
            expected,
            actual,
        });
    }

    let file_key = match tag {
        FILE_KEY_TAG_NTFS64 => FileKey::Ntfs64(u64::from_le_bytes(
            bytes[offset..offset + 8]
                .try_into()
                .expect("fixed u64 byte range"),
        )),
        FILE_KEY_TAG_REFS128 => FileKey::Refs128(u128::from_le_bytes(
            bytes[offset..offset + 16]
                .try_into()
                .expect("fixed u128 byte range"),
        )),
        FILE_KEY_TAG_FILE_ID_128 => FileKey::FileId128(
            bytes[offset..offset + 16]
                .try_into()
                .expect("fixed 128-bit file id byte range"),
        ),
        _ => unreachable!("unknown file key tags are rejected before decoding"),
    };

    Ok((file_key, expected))
}

/// Item segment content encoding failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ItemSegmentEncodeError {
    NonSequentialItemId {
        expected: ItemId,
        actual: ItemId,
    },
    DuplicateFileIdentity {
        item_id: ItemId,
        existing: ItemId,
        identity: FileIdentity,
    },
}

/// Item segment content parsing or validation failures.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ItemSegmentDecodeError {
    HeaderTooShort {
        expected: usize,
        actual: usize,
    },
    RowHeaderTooShort {
        item_id: ItemId,
        expected: usize,
        actual: usize,
    },
    NonSequentialItemId {
        expected: ItemId,
        actual: ItemId,
    },
    UnknownFileKeyTag {
        item_id: ItemId,
        tag: u8,
    },
    TruncatedFileKey {
        item_id: ItemId,
        tag: u8,
        expected: usize,
        actual: usize,
    },
    DuplicateFileIdentity {
        item_id: ItemId,
        existing: ItemId,
        identity: FileIdentity,
    },
    TrailingBytes {
        expected_end: usize,
        actual_len: usize,
    },
}

/// Fixed byte length of the metadata segment row-count prefix.
pub const METADATA_SEGMENT_ROW_COUNT_LEN: usize = 4;

/// Fixed byte length of one metadata row header before file-key and name bytes.
pub const METADATA_SEGMENT_ROW_HEADER_LEN: usize =
    8 + 4 + 4 + 1 + 1 + 1 + 1 + 1 + 8 + 8 + 8 + 8 + 8 + 4;

const PARENT_FILE_KEY_ABSENT_TAG: u8 = 0;
const PARENT_FILE_KEY_PRESENT_TAG: u8 = 1;
const ITEM_KIND_TAG_FILE: u8 = 1;
const ITEM_KIND_TAG_DIRECTORY: u8 = 2;
const ITEM_KIND_TAG_OTHER: u8 = 3;
const ITEM_LIFECYCLE_TAG_ACTIVE: u8 = 1;
const ITEM_LIFECYCLE_TAG_TOMBSTONED: u8 = 2;
const ITEM_LIFECYCLE_TAG_DIRTY: u8 = 3;
const ITEM_LIFECYCLE_TAG_UNKNOWN: u8 = 4;

/// Encode metadata rows into deterministic segment content bytes.
///
/// The returned payload contains no segment envelope. It is intended to be
/// wrapped by `encode_snapshot_segment_bytes` when a full segment buffer is
/// needed. Rows must form dense `ItemId` values starting at 1; unordered input
/// is sorted by `ItemId` before encoding.
pub fn encode_metadata_segment_rows(
    rows: &[ItemMetadata],
) -> Result<Vec<u8>, MetadataSegmentEncodeError> {
    let mut ordered = rows.iter().collect::<Vec<_>>();
    ordered.sort_by_key(|row| row.item_id());

    for (index, row) in ordered.iter().enumerate() {
        let expected = ItemId::new(
            (index + 1)
                .try_into()
                .expect("metadata row id must fit in u64"),
        );
        if row.item_id() != expected {
            return Err(MetadataSegmentEncodeError::NonSequentialItemId {
                expected,
                actual: row.item_id(),
            });
        }
    }

    let row_count: u32 = ordered
        .len()
        .try_into()
        .expect("metadata row count must fit in u32");
    let byte_len = METADATA_SEGMENT_ROW_COUNT_LEN
        + ordered
            .iter()
            .map(|row| {
                METADATA_SEGMENT_ROW_HEADER_LEN
                    + file_key_byte_len(row.file_key())
                    + row.parent_file_key().map_or(0, file_key_byte_len)
                    + row.name().len()
            })
            .sum::<usize>();
    let mut bytes = Vec::with_capacity(byte_len);

    bytes.extend_from_slice(&row_count.to_le_bytes());
    for row in ordered {
        let name_len: u32 = row
            .name()
            .len()
            .try_into()
            .expect("metadata name byte length must fit in u32");
        let (parent_presence, parent_tag) = match row.parent_file_key() {
            Some(file_key) => (PARENT_FILE_KEY_PRESENT_TAG, file_key_tag(file_key)),
            None => (PARENT_FILE_KEY_ABSENT_TAG, 0),
        };

        bytes.extend_from_slice(&row.item_id().get().to_le_bytes());
        bytes.extend_from_slice(&row.volume_id().get().to_le_bytes());
        bytes.extend_from_slice(&name_len.to_le_bytes());
        bytes.push(file_key_tag(row.file_key()));
        bytes.push(parent_presence);
        bytes.push(parent_tag);
        bytes.push(item_kind_tag(row.kind()));
        bytes.push(item_lifecycle_tag(row.lifecycle()));
        bytes.extend_from_slice(&row.size_bytes().to_le_bytes());
        bytes.extend_from_slice(&row.timestamps().created_utc_100ns().to_le_bytes());
        bytes.extend_from_slice(&row.timestamps().modified_utc_100ns().to_le_bytes());
        bytes.extend_from_slice(&row.timestamps().accessed_utc_100ns().to_le_bytes());
        bytes.extend_from_slice(&row.timestamps().changed_utc_100ns().to_le_bytes());
        bytes.extend_from_slice(&row.attributes().to_le_bytes());
        write_file_key_bytes(row.file_key(), &mut bytes);
        if let Some(parent_file_key) = row.parent_file_key() {
            write_file_key_bytes(parent_file_key, &mut bytes);
        }
        bytes.extend_from_slice(row.name().as_bytes());
    }

    Ok(bytes)
}

/// Decode metadata rows from deterministic segment content bytes.
pub fn decode_metadata_segment_rows(
    bytes: &[u8],
) -> Result<Vec<ItemMetadata>, MetadataSegmentDecodeError> {
    if bytes.len() < METADATA_SEGMENT_ROW_COUNT_LEN {
        return Err(MetadataSegmentDecodeError::HeaderTooShort {
            expected: METADATA_SEGMENT_ROW_COUNT_LEN,
            actual: bytes.len(),
        });
    }

    let row_count = u32::from_le_bytes(bytes[0..4].try_into().expect("fixed u32 byte range"));
    let mut offset = METADATA_SEGMENT_ROW_COUNT_LEN;
    let mut rows = Vec::with_capacity(row_count as usize);

    for row_index in 0..row_count as usize {
        let expected = ItemId::new(
            (row_index + 1)
                .try_into()
                .expect("decoded metadata row id must fit in u64"),
        );
        if bytes.len().saturating_sub(offset) < METADATA_SEGMENT_ROW_HEADER_LEN {
            return Err(MetadataSegmentDecodeError::RowHeaderTooShort {
                item_id: expected,
                expected: METADATA_SEGMENT_ROW_HEADER_LEN,
                actual: bytes.len().saturating_sub(offset),
            });
        }

        let item_id = ItemId::new(read_metadata_row_u64(bytes, offset));
        offset += 8;
        if item_id != expected {
            return Err(MetadataSegmentDecodeError::NonSequentialItemId {
                expected,
                actual: item_id,
            });
        }

        let volume_id = VolumeId::new(read_metadata_row_u32(bytes, offset));
        offset += 4;
        let name_len = read_metadata_row_u32(bytes, offset) as usize;
        offset += 4;
        let file_key_tag = bytes[offset];
        offset += 1;
        let parent_presence = bytes[offset];
        offset += 1;
        let parent_file_key_tag = bytes[offset];
        offset += 1;
        let kind_tag = bytes[offset];
        offset += 1;
        let lifecycle_tag = bytes[offset];
        offset += 1;
        let size_bytes = read_metadata_row_u64(bytes, offset);
        offset += 8;
        let timestamps = ItemTimestamps::new(
            read_metadata_row_u64(bytes, offset),
            read_metadata_row_u64(bytes, offset + 8),
            read_metadata_row_u64(bytes, offset + 16),
            read_metadata_row_u64(bytes, offset + 24),
        );
        offset += 32;
        let attributes = read_metadata_row_u32(bytes, offset);
        offset += 4;

        if file_key_len_for_tag(file_key_tag).is_none() {
            return Err(MetadataSegmentDecodeError::UnknownFileKeyTag {
                item_id,
                tag: file_key_tag,
            });
        }
        validate_metadata_parent_tag(item_id, parent_presence, parent_file_key_tag)?;
        let kind = item_kind_from_tag(item_id, kind_tag)?;
        let lifecycle = item_lifecycle_from_tag(item_id, lifecycle_tag)?;

        let (file_key, file_key_len) =
            read_metadata_file_key_bytes(bytes, offset, item_id, file_key_tag, false)?;
        offset += file_key_len;

        let parent_file_key = if parent_presence == PARENT_FILE_KEY_PRESENT_TAG {
            let (parent_file_key, parent_file_key_len) =
                read_metadata_file_key_bytes(bytes, offset, item_id, parent_file_key_tag, true)?;
            offset += parent_file_key_len;
            Some(parent_file_key)
        } else {
            None
        };

        let remaining = bytes.len().saturating_sub(offset);
        if remaining < name_len {
            return Err(MetadataSegmentDecodeError::TruncatedName {
                item_id,
                expected: name_len,
                actual: remaining,
            });
        }
        let name = std::str::from_utf8(&bytes[offset..offset + name_len])
            .map_err(|_| MetadataSegmentDecodeError::InvalidUtf8Name(item_id))?
            .to_owned();
        offset += name_len;

        rows.push(ItemMetadata::new(ItemMetadataInput {
            item_id,
            volume_id,
            file_key,
            parent_file_key,
            name,
            kind,
            size_bytes,
            timestamps,
            attributes,
            lifecycle,
        }));
    }

    if offset != bytes.len() {
        return Err(MetadataSegmentDecodeError::TrailingBytes {
            expected_end: offset,
            actual_len: bytes.len(),
        });
    }

    Ok(rows)
}

fn read_metadata_row_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes[offset..offset + 4]
            .try_into()
            .expect("fixed u32 byte range"),
    )
}

fn read_metadata_row_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(
        bytes[offset..offset + 8]
            .try_into()
            .expect("fixed u64 byte range"),
    )
}

fn validate_metadata_parent_tag(
    item_id: ItemId,
    presence: u8,
    tag: u8,
) -> Result<(), MetadataSegmentDecodeError> {
    match (presence, tag) {
        (PARENT_FILE_KEY_ABSENT_TAG, 0) => Ok(()),
        (PARENT_FILE_KEY_ABSENT_TAG, tag) => {
            Err(MetadataSegmentDecodeError::ParentTagWithoutPresence { item_id, tag })
        }
        (PARENT_FILE_KEY_PRESENT_TAG, 0) => {
            Err(MetadataSegmentDecodeError::MissingParentFileKeyTag(item_id))
        }
        (PARENT_FILE_KEY_PRESENT_TAG, tag) => {
            if file_key_len_for_tag(tag).is_some() {
                Ok(())
            } else {
                Err(MetadataSegmentDecodeError::UnknownParentFileKeyTag { item_id, tag })
            }
        }
        (tag, _) => Err(MetadataSegmentDecodeError::InvalidParentPresenceTag { item_id, tag }),
    }
}

fn read_metadata_file_key_bytes(
    bytes: &[u8],
    offset: usize,
    item_id: ItemId,
    tag: u8,
    is_parent: bool,
) -> Result<(FileKey, usize), MetadataSegmentDecodeError> {
    let expected = file_key_len_for_tag(tag)
        .ok_or(MetadataSegmentDecodeError::UnknownFileKeyTag { item_id, tag })?;
    let actual = bytes.len().saturating_sub(offset);
    if actual < expected {
        return if is_parent {
            Err(MetadataSegmentDecodeError::TruncatedParentFileKey {
                item_id,
                tag,
                expected,
                actual,
            })
        } else {
            Err(MetadataSegmentDecodeError::TruncatedFileKey {
                item_id,
                tag,
                expected,
                actual,
            })
        };
    }

    let file_key = match tag {
        FILE_KEY_TAG_NTFS64 => FileKey::Ntfs64(u64::from_le_bytes(
            bytes[offset..offset + 8]
                .try_into()
                .expect("fixed u64 byte range"),
        )),
        FILE_KEY_TAG_REFS128 => FileKey::Refs128(u128::from_le_bytes(
            bytes[offset..offset + 16]
                .try_into()
                .expect("fixed u128 byte range"),
        )),
        FILE_KEY_TAG_FILE_ID_128 => FileKey::FileId128(
            bytes[offset..offset + 16]
                .try_into()
                .expect("fixed 128-bit file id byte range"),
        ),
        _ => unreachable!("unknown file key tags are rejected before decoding"),
    };

    Ok((file_key, expected))
}

const fn item_kind_tag(kind: ItemKind) -> u8 {
    match kind {
        ItemKind::File => ITEM_KIND_TAG_FILE,
        ItemKind::Directory => ITEM_KIND_TAG_DIRECTORY,
        ItemKind::Other => ITEM_KIND_TAG_OTHER,
    }
}

fn item_kind_from_tag(item_id: ItemId, tag: u8) -> Result<ItemKind, MetadataSegmentDecodeError> {
    match tag {
        ITEM_KIND_TAG_FILE => Ok(ItemKind::File),
        ITEM_KIND_TAG_DIRECTORY => Ok(ItemKind::Directory),
        ITEM_KIND_TAG_OTHER => Ok(ItemKind::Other),
        _ => Err(MetadataSegmentDecodeError::InvalidItemKindTag { item_id, tag }),
    }
}

const fn item_lifecycle_tag(lifecycle: ItemLifecycle) -> u8 {
    match lifecycle {
        ItemLifecycle::Active => ITEM_LIFECYCLE_TAG_ACTIVE,
        ItemLifecycle::Tombstoned => ITEM_LIFECYCLE_TAG_TOMBSTONED,
        ItemLifecycle::Dirty => ITEM_LIFECYCLE_TAG_DIRTY,
        ItemLifecycle::Unknown => ITEM_LIFECYCLE_TAG_UNKNOWN,
    }
}

fn item_lifecycle_from_tag(
    item_id: ItemId,
    tag: u8,
) -> Result<ItemLifecycle, MetadataSegmentDecodeError> {
    match tag {
        ITEM_LIFECYCLE_TAG_ACTIVE => Ok(ItemLifecycle::Active),
        ITEM_LIFECYCLE_TAG_TOMBSTONED => Ok(ItemLifecycle::Tombstoned),
        ITEM_LIFECYCLE_TAG_DIRTY => Ok(ItemLifecycle::Dirty),
        ITEM_LIFECYCLE_TAG_UNKNOWN => Ok(ItemLifecycle::Unknown),
        _ => Err(MetadataSegmentDecodeError::InvalidItemLifecycleTag { item_id, tag }),
    }
}

/// Metadata segment content encoding failures.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MetadataSegmentEncodeError {
    NonSequentialItemId { expected: ItemId, actual: ItemId },
}

/// Metadata segment content parsing or validation failures.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum MetadataSegmentDecodeError {
    HeaderTooShort {
        expected: usize,
        actual: usize,
    },
    RowHeaderTooShort {
        item_id: ItemId,
        expected: usize,
        actual: usize,
    },
    NonSequentialItemId {
        expected: ItemId,
        actual: ItemId,
    },
    UnknownFileKeyTag {
        item_id: ItemId,
        tag: u8,
    },
    InvalidParentPresenceTag {
        item_id: ItemId,
        tag: u8,
    },
    ParentTagWithoutPresence {
        item_id: ItemId,
        tag: u8,
    },
    MissingParentFileKeyTag(ItemId),
    UnknownParentFileKeyTag {
        item_id: ItemId,
        tag: u8,
    },
    InvalidItemKindTag {
        item_id: ItemId,
        tag: u8,
    },
    InvalidItemLifecycleTag {
        item_id: ItemId,
        tag: u8,
    },
    TruncatedFileKey {
        item_id: ItemId,
        tag: u8,
        expected: usize,
        actual: usize,
    },
    TruncatedParentFileKey {
        item_id: ItemId,
        tag: u8,
        expected: usize,
        actual: usize,
    },
    TruncatedName {
        item_id: ItemId,
        expected: usize,
        actual: usize,
    },
    InvalidUtf8Name(ItemId),
    TrailingBytes {
        expected_end: usize,
        actual_len: usize,
    },
}

/// Manifest entry for one segment. The logical name is not opened here.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotManifestSegment {
    descriptor: SnapshotSegmentDescriptor,
    logical_name: String,
}

impl SnapshotManifestSegment {
    #[must_use]
    pub fn new(descriptor: SnapshotSegmentDescriptor, logical_name: impl Into<String>) -> Self {
        Self {
            descriptor,
            logical_name: logical_name.into(),
        }
    }

    #[must_use]
    pub const fn descriptor(&self) -> SnapshotSegmentDescriptor {
        self.descriptor
    }

    #[must_use]
    pub fn logical_name(&self) -> &str {
        &self.logical_name
    }
}

/// Categories for malformed in-memory manifest metadata.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CorruptManifestReason {
    EmptySegmentName(SnapshotSegmentKind),
    ZeroSegmentFormatVersion(SnapshotSegmentKind),
    SegmentGenerationMismatch {
        kind: SnapshotSegmentKind,
        expected: SnapshotGeneration,
        actual: SnapshotGeneration,
    },
}

/// Pure manifest validation failures used before any disk I/O exists.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SnapshotManifestError {
    SchemaMismatch {
        expected: SnapshotSchemaVersion,
        actual: SnapshotSchemaVersion,
    },
    MissingRequiredSegment(SnapshotSegmentKind),
    DuplicateSegment(SnapshotSegmentKind),
    CorruptManifest(CorruptManifestReason),
}

/// In-memory manifest identity for a future durable snapshot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotManifest {
    schema_version: SnapshotSchemaVersion,
    generation: SnapshotGeneration,
    segments: Vec<SnapshotManifestSegment>,
    journal_checkpoints: Vec<JournalCheckpoint>,
}

impl SnapshotManifest {
    #[must_use]
    pub fn new(
        schema_version: SnapshotSchemaVersion,
        generation: SnapshotGeneration,
        journal_checkpoints: Vec<JournalCheckpoint>,
    ) -> Self {
        Self {
            schema_version,
            generation,
            segments: Vec::new(),
            journal_checkpoints,
        }
    }

    #[must_use]
    pub fn with_segments(
        schema_version: SnapshotSchemaVersion,
        generation: SnapshotGeneration,
        segments: Vec<SnapshotManifestSegment>,
        journal_checkpoints: Vec<JournalCheckpoint>,
    ) -> Self {
        Self {
            schema_version,
            generation,
            segments,
            journal_checkpoints,
        }
    }

    #[must_use]
    pub const fn schema_version(&self) -> SnapshotSchemaVersion {
        self.schema_version
    }

    #[must_use]
    pub const fn generation(&self) -> SnapshotGeneration {
        self.generation
    }

    #[must_use]
    pub fn segments(&self) -> &[SnapshotManifestSegment] {
        &self.segments
    }

    #[must_use]
    pub fn journal_checkpoints(&self) -> &[JournalCheckpoint] {
        &self.journal_checkpoints
    }

    #[must_use]
    pub fn segments_in_deterministic_order(&self) -> Vec<&SnapshotManifestSegment> {
        let mut segments = self.segments.iter().collect::<Vec<_>>();
        segments.sort_by(|left, right| {
            left.descriptor()
                .kind()
                .deterministic_order()
                .cmp(&right.descriptor().kind().deterministic_order())
                .then_with(|| left.logical_name().cmp(right.logical_name()))
        });
        segments
    }

    pub fn validate(
        &self,
        expected_schema: SnapshotSchemaVersion,
    ) -> Result<(), SnapshotManifestError> {
        if self.schema_version != expected_schema {
            return Err(SnapshotManifestError::SchemaMismatch {
                expected: expected_schema,
                actual: self.schema_version,
            });
        }

        let mut seen = HashSet::new();
        for segment in &self.segments {
            let descriptor = segment.descriptor();
            if segment.logical_name().is_empty() {
                return Err(SnapshotManifestError::CorruptManifest(
                    CorruptManifestReason::EmptySegmentName(descriptor.kind()),
                ));
            }
            if descriptor.format_version().get() == 0 {
                return Err(SnapshotManifestError::CorruptManifest(
                    CorruptManifestReason::ZeroSegmentFormatVersion(descriptor.kind()),
                ));
            }
            if descriptor.generation() != self.generation {
                return Err(SnapshotManifestError::CorruptManifest(
                    CorruptManifestReason::SegmentGenerationMismatch {
                        kind: descriptor.kind(),
                        expected: self.generation,
                        actual: descriptor.generation(),
                    },
                ));
            }
            if !seen.insert(descriptor.kind()) {
                return Err(SnapshotManifestError::DuplicateSegment(descriptor.kind()));
            }
        }

        for required in SnapshotSegmentKind::REQUIRED {
            if !seen.contains(&required) {
                return Err(SnapshotManifestError::MissingRequiredSegment(required));
            }
        }

        Ok(())
    }
}

/// Pure consistency failures between a validated manifest and borrowed segment bytes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SnapshotManifestSegmentValidationError {
    Manifest(SnapshotManifestError),
    SegmentBytes(SnapshotSegmentByteDecodeError),
    MissingSegmentBytes(SnapshotSegmentKind),
    DuplicateSegmentBytes(SnapshotSegmentKind),
    UnexpectedSegmentBytes(SnapshotSegmentKind),
    DescriptorMismatch {
        kind: SnapshotSegmentKind,
        expected: SnapshotSegmentDescriptor,
        actual: SnapshotSegmentDescriptor,
    },
}

/// Validate that borrowed encoded segment bytes match a snapshot manifest.
///
/// This boundary is intentionally pre-filesystem: it does not resolve logical
/// segment names, open paths, or own decoded row payloads.
pub fn validate_snapshot_manifest_segments<'a, I>(
    manifest: &SnapshotManifest,
    expected_schema: SnapshotSchemaVersion,
    segments: I,
) -> Result<(), SnapshotManifestSegmentValidationError>
where
    I: IntoIterator<Item = &'a [u8]>,
{
    manifest
        .validate(expected_schema)
        .map_err(SnapshotManifestSegmentValidationError::Manifest)?;

    let mut expected_by_kind = HashMap::new();
    for segment in manifest.segments() {
        let descriptor = segment.descriptor();
        expected_by_kind.insert(descriptor.kind(), descriptor);
    }

    let mut seen_bytes = HashSet::new();
    for segment_bytes in segments {
        let segment = decode_snapshot_segment_bytes(segment_bytes)
            .map_err(SnapshotManifestSegmentValidationError::SegmentBytes)?;
        let actual = segment.envelope().descriptor();
        let kind = actual.kind();

        if !seen_bytes.insert(kind) {
            return Err(SnapshotManifestSegmentValidationError::DuplicateSegmentBytes(kind));
        }

        let Some(expected) = expected_by_kind.get(&kind).copied() else {
            return Err(SnapshotManifestSegmentValidationError::UnexpectedSegmentBytes(kind));
        };

        if actual != expected {
            return Err(SnapshotManifestSegmentValidationError::DescriptorMismatch {
                kind,
                expected,
                actual,
            });
        }
    }

    for segment in manifest.segments_in_deterministic_order() {
        let kind = segment.descriptor().kind();
        if !seen_bytes.contains(&kind) {
            return Err(SnapshotManifestSegmentValidationError::MissingSegmentBytes(
                kind,
            ));
        }
    }

    Ok(())
}

/// Pure checkpoint durability boundary for future checkpoint persistence.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct CheckpointDurability {
    checkpoint_generation: SnapshotGeneration,
    durable_snapshot_generation: SnapshotGeneration,
}

impl CheckpointDurability {
    #[must_use]
    pub const fn new(
        checkpoint_generation: SnapshotGeneration,
        durable_snapshot_generation: SnapshotGeneration,
    ) -> Self {
        Self {
            checkpoint_generation,
            durable_snapshot_generation,
        }
    }

    #[must_use]
    pub const fn checkpoint_generation(self) -> SnapshotGeneration {
        self.checkpoint_generation
    }

    #[must_use]
    pub const fn durable_snapshot_generation(self) -> SnapshotGeneration {
        self.durable_snapshot_generation
    }

    #[must_use]
    pub fn is_durable(self) -> bool {
        self.checkpoint_generation <= self.durable_snapshot_generation
    }
}

/// In-memory recovery decision before any manifest pointer or file loading exists.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotRecoveryDecision {
    UseCurrent(SnapshotGeneration),
    UseLastKnownGood(SnapshotGeneration),
    Rebuild,
}

#[must_use]
pub fn choose_snapshot_for_recovery(
    current: Option<&SnapshotManifest>,
    last_known_good: Option<&SnapshotManifest>,
    expected_schema: SnapshotSchemaVersion,
) -> SnapshotRecoveryDecision {
    if let Some(current) = current {
        if current.validate(expected_schema).is_ok() {
            return SnapshotRecoveryDecision::UseCurrent(current.generation());
        }
    }

    if let Some(last_known_good) = last_known_good {
        if last_known_good.validate(expected_schema).is_ok() {
            return SnapshotRecoveryDecision::UseLastKnownGood(last_known_good.generation());
        }
    }

    SnapshotRecoveryDecision::Rebuild
}

/// In-memory manifest pointer observations for the future commit protocol.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ManifestPointerSet {
    staged: Option<SnapshotGeneration>,
    pending: Option<SnapshotGeneration>,
    current: Option<SnapshotGeneration>,
    last_known_good: Option<SnapshotGeneration>,
}

impl ManifestPointerSet {
    #[must_use]
    pub const fn new(
        staged: Option<SnapshotGeneration>,
        pending: Option<SnapshotGeneration>,
        current: Option<SnapshotGeneration>,
        last_known_good: Option<SnapshotGeneration>,
    ) -> Self {
        Self {
            staged,
            pending,
            current,
            last_known_good,
        }
    }

    #[must_use]
    pub const fn staged(self) -> Option<SnapshotGeneration> {
        self.staged
    }

    #[must_use]
    pub const fn pending(self) -> Option<SnapshotGeneration> {
        self.pending
    }

    #[must_use]
    pub const fn current(self) -> Option<SnapshotGeneration> {
        self.current
    }

    #[must_use]
    pub const fn last_known_good(self) -> Option<SnapshotGeneration> {
        self.last_known_good
    }
}

/// Pure commit protocol state before any manifest pointer file exists.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SnapshotCommitState {
    durable_manifest_generation: Option<SnapshotGeneration>,
    pointers: ManifestPointerSet,
}

impl SnapshotCommitState {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            durable_manifest_generation: None,
            pointers: ManifestPointerSet::new(None, None, None, None),
        }
    }

    #[must_use]
    pub const fn from_pointers(pointers: ManifestPointerSet) -> Self {
        Self {
            durable_manifest_generation: None,
            pointers,
        }
    }

    #[must_use]
    pub const fn durable_manifest_generation(self) -> Option<SnapshotGeneration> {
        self.durable_manifest_generation
    }

    #[must_use]
    pub const fn pointers(self) -> ManifestPointerSet {
        self.pointers
    }

    pub fn stage_manifest(
        mut self,
        manifest: &SnapshotManifest,
        expected_schema: SnapshotSchemaVersion,
    ) -> Result<Self, SnapshotCommitError> {
        manifest
            .validate(expected_schema)
            .map_err(SnapshotCommitError::InvalidManifest)?;

        if let Some(current) = self.pointers.current() {
            if manifest.generation() <= current {
                return Err(SnapshotCommitError::GenerationNotNewer {
                    candidate: manifest.generation(),
                    current: Some(current),
                });
            }
        }

        self.pointers.staged = Some(manifest.generation());
        Ok(self)
    }

    pub fn mark_staged_manifest_durable(
        mut self,
        generation: SnapshotGeneration,
    ) -> Result<Self, SnapshotCommitError> {
        if self.pointers.staged() != Some(generation) {
            return Err(SnapshotCommitError::StagedGenerationMismatch {
                expected: self.pointers.staged(),
                actual: generation,
            });
        }

        self.durable_manifest_generation = Some(generation);
        self.pointers.staged = None;
        Ok(self)
    }

    pub fn publish_pending(
        mut self,
        generation: SnapshotGeneration,
    ) -> Result<Self, SnapshotCommitError> {
        if !manifest_generation_is_durable(generation, self.durable_manifest_generation) {
            return Err(SnapshotCommitError::ManifestGenerationNotDurable {
                requested: generation,
                durable: self.durable_manifest_generation,
            });
        }

        self.pointers.pending = Some(generation);
        Ok(self)
    }

    pub fn promote_pending_to_current(mut self) -> Result<Self, SnapshotCommitError> {
        let pending = self
            .pointers
            .pending()
            .ok_or(SnapshotCommitError::NoPendingManifest)?;
        if !manifest_generation_is_durable(pending, self.durable_manifest_generation) {
            return Err(SnapshotCommitError::ManifestGenerationNotDurable {
                requested: pending,
                durable: self.durable_manifest_generation,
            });
        }

        if let Some(current) = self.pointers.current() {
            self.pointers.last_known_good = Some(current);
        }
        self.pointers.current = Some(pending);
        self.pointers.pending = None;
        Ok(self)
    }

    #[must_use]
    pub fn checkpoint_write_decision(
        self,
        checkpoint_generation: SnapshotGeneration,
    ) -> CheckpointWriteDecision {
        match self.durable_manifest_generation {
            None => CheckpointWriteDecision::Blocked(CheckpointWriteBlocker::NoDurableManifest),
            Some(durable_manifest) if checkpoint_generation > durable_manifest => {
                CheckpointWriteDecision::Blocked(
                    CheckpointWriteBlocker::CheckpointAfterDurableManifest {
                        checkpoint: checkpoint_generation,
                        durable_manifest,
                    },
                )
            }
            Some(_) => CheckpointWriteDecision::Eligible,
        }
    }
}

impl Default for SnapshotCommitState {
    fn default() -> Self {
        Self::new()
    }
}

/// Pure commit protocol transition failures.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SnapshotCommitError {
    InvalidManifest(SnapshotManifestError),
    GenerationNotNewer {
        candidate: SnapshotGeneration,
        current: Option<SnapshotGeneration>,
    },
    StagedGenerationMismatch {
        expected: Option<SnapshotGeneration>,
        actual: SnapshotGeneration,
    },
    ManifestGenerationNotDurable {
        requested: SnapshotGeneration,
        durable: Option<SnapshotGeneration>,
    },
    NoPendingManifest,
}

/// Decision for whether a future checkpoint write would be valid.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckpointWriteDecision {
    Eligible,
    Blocked(CheckpointWriteBlocker),
}

/// Reason checkpoint publication is not yet allowed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CheckpointWriteBlocker {
    NoDurableManifest,
    CheckpointAfterDurableManifest {
        checkpoint: SnapshotGeneration,
        durable_manifest: SnapshotGeneration,
    },
}

/// In-memory manifest candidates observed during commit recovery.
#[derive(Clone, Copy, Debug)]
pub struct CommitRecoveryManifests<'a> {
    staged: Option<&'a SnapshotManifest>,
    pending: Option<&'a SnapshotManifest>,
    current: Option<&'a SnapshotManifest>,
    last_known_good: Option<&'a SnapshotManifest>,
}

impl<'a> CommitRecoveryManifests<'a> {
    #[must_use]
    pub const fn new(
        staged: Option<&'a SnapshotManifest>,
        pending: Option<&'a SnapshotManifest>,
        current: Option<&'a SnapshotManifest>,
        last_known_good: Option<&'a SnapshotManifest>,
    ) -> Self {
        Self {
            staged,
            pending,
            current,
            last_known_good,
        }
    }

    #[must_use]
    pub const fn staged(self) -> Option<&'a SnapshotManifest> {
        self.staged
    }

    #[must_use]
    pub const fn pending(self) -> Option<&'a SnapshotManifest> {
        self.pending
    }

    #[must_use]
    pub const fn current(self) -> Option<&'a SnapshotManifest> {
        self.current
    }

    #[must_use]
    pub const fn last_known_good(self) -> Option<&'a SnapshotManifest> {
        self.last_known_good
    }
}

/// Recovery action for an interrupted pure commit protocol.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommitRecoveryDecision {
    CompletePending {
        pending: SnapshotGeneration,
        previous_current: Option<SnapshotGeneration>,
    },
    UseCurrent(SnapshotGeneration),
    UseLastKnownGood(SnapshotGeneration),
    Rebuild,
}

#[must_use]
pub fn decide_commit_recovery(
    manifests: CommitRecoveryManifests<'_>,
    expected_schema: SnapshotSchemaVersion,
) -> CommitRecoveryDecision {
    let current = valid_manifest_generation(manifests.current(), expected_schema);
    if let Some(pending) = valid_manifest_generation(manifests.pending(), expected_schema) {
        if current.is_none_or(|current| pending > current) {
            return CommitRecoveryDecision::CompletePending {
                pending,
                previous_current: current,
            };
        }
    }

    if let Some(current) = current {
        return CommitRecoveryDecision::UseCurrent(current);
    }

    if let Some(last_known_good) =
        valid_manifest_generation(manifests.last_known_good(), expected_schema)
    {
        return CommitRecoveryDecision::UseLastKnownGood(last_known_good);
    }

    let _ = manifests.staged();
    CommitRecoveryDecision::Rebuild
}

fn manifest_generation_is_durable(
    generation: SnapshotGeneration,
    durable_manifest_generation: Option<SnapshotGeneration>,
) -> bool {
    durable_manifest_generation.is_some_and(|durable| generation <= durable)
}

fn valid_manifest_generation(
    manifest: Option<&SnapshotManifest>,
    expected_schema: SnapshotSchemaVersion,
) -> Option<SnapshotGeneration> {
    manifest
        .filter(|manifest| manifest.validate(expected_schema).is_ok())
        .map(SnapshotManifest::generation)
}

/// Monotonic sequence identifier for the future project-owned update log.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct UpdateSequenceNumber(u64);

impl UpdateSequenceNumber {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Coarse update-log entry class for validation and replay planning.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum UpdateLogEntryClass {
    Upsert,
    Tombstone,
    Rename,
    CheckpointBoundary,
}

/// In-memory update-log entry kind before any WAL file format exists.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UpdateLogEntryKind {
    Upsert,
    Tombstone,
    Rename {
        new_parent_file_key: Option<FileKey>,
        new_name: String,
    },
    CheckpointBoundary {
        checkpoint: JournalCheckpoint,
    },
}

impl UpdateLogEntryKind {
    #[must_use]
    pub const fn class(&self) -> UpdateLogEntryClass {
        match self {
            Self::Upsert => UpdateLogEntryClass::Upsert,
            Self::Tombstone => UpdateLogEntryClass::Tombstone,
            Self::Rename { .. } => UpdateLogEntryClass::Rename,
            Self::CheckpointBoundary { .. } => UpdateLogEntryClass::CheckpointBoundary,
        }
    }
}

/// Project-owned in-memory update-log entry.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpdateLogEntry {
    sequence: UpdateSequenceNumber,
    snapshot_generation: SnapshotGeneration,
    item_identity: Option<FileIdentity>,
    kind: UpdateLogEntryKind,
}

impl UpdateLogEntry {
    #[must_use]
    pub const fn upsert(
        sequence: UpdateSequenceNumber,
        snapshot_generation: SnapshotGeneration,
        identity: FileIdentity,
    ) -> Self {
        Self {
            sequence,
            snapshot_generation,
            item_identity: Some(identity),
            kind: UpdateLogEntryKind::Upsert,
        }
    }

    #[must_use]
    pub const fn tombstone(
        sequence: UpdateSequenceNumber,
        snapshot_generation: SnapshotGeneration,
        identity: FileIdentity,
    ) -> Self {
        Self {
            sequence,
            snapshot_generation,
            item_identity: Some(identity),
            kind: UpdateLogEntryKind::Tombstone,
        }
    }

    #[must_use]
    pub fn rename(
        sequence: UpdateSequenceNumber,
        snapshot_generation: SnapshotGeneration,
        identity: FileIdentity,
        new_parent_file_key: Option<FileKey>,
        new_name: impl Into<String>,
    ) -> Self {
        Self {
            sequence,
            snapshot_generation,
            item_identity: Some(identity),
            kind: UpdateLogEntryKind::Rename {
                new_parent_file_key,
                new_name: new_name.into(),
            },
        }
    }

    #[must_use]
    pub const fn checkpoint_boundary(
        sequence: UpdateSequenceNumber,
        snapshot_generation: SnapshotGeneration,
        checkpoint: JournalCheckpoint,
    ) -> Self {
        Self {
            sequence,
            snapshot_generation,
            item_identity: None,
            kind: UpdateLogEntryKind::CheckpointBoundary { checkpoint },
        }
    }

    #[must_use]
    pub const fn sequence(&self) -> UpdateSequenceNumber {
        self.sequence
    }

    #[must_use]
    pub const fn snapshot_generation(&self) -> SnapshotGeneration {
        self.snapshot_generation
    }

    #[must_use]
    pub const fn item_identity(&self) -> Option<FileIdentity> {
        self.item_identity
    }

    #[must_use]
    pub const fn kind(&self) -> &UpdateLogEntryKind {
        &self.kind
    }

    #[must_use]
    pub const fn class(&self) -> UpdateLogEntryClass {
        self.kind.class()
    }
}

/// Pure update-log validation failures before any WAL files exist.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UpdateLogValidationError {
    ZeroSequence,
    NonIncreasingSequence {
        previous: UpdateSequenceNumber,
        current: UpdateSequenceNumber,
    },
    ExpectedCheckpointBoundary(UpdateLogEntryClass),
    NoDurableSnapshotGeneration,
    CheckpointBoundaryAfterDurableSnapshot {
        checkpoint: SnapshotGeneration,
        durable_snapshot: SnapshotGeneration,
    },
}

pub fn validate_update_log_entries(
    entries: &[UpdateLogEntry],
) -> Result<(), UpdateLogValidationError> {
    let mut previous = None;
    for entry in entries {
        let current = entry.sequence();
        if current.get() == 0 {
            return Err(UpdateLogValidationError::ZeroSequence);
        }

        if let Some(previous) = previous {
            if current <= previous {
                return Err(UpdateLogValidationError::NonIncreasingSequence { previous, current });
            }
        }
        previous = Some(current);
    }

    Ok(())
}

pub fn validate_update_log_checkpoint_boundary(
    entry: &UpdateLogEntry,
    durable_snapshot_generation: Option<SnapshotGeneration>,
) -> Result<(), UpdateLogValidationError> {
    if entry.class() != UpdateLogEntryClass::CheckpointBoundary {
        return Err(UpdateLogValidationError::ExpectedCheckpointBoundary(
            entry.class(),
        ));
    }

    let durable_snapshot =
        durable_snapshot_generation.ok_or(UpdateLogValidationError::NoDurableSnapshotGeneration)?;
    if entry.snapshot_generation() > durable_snapshot {
        return Err(
            UpdateLogValidationError::CheckpointBoundaryAfterDurableSnapshot {
                checkpoint: entry.snapshot_generation(),
                durable_snapshot,
            },
        );
    }

    Ok(())
}

/// Replay decision from one durable snapshot generation plus ordered entries.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UpdateLogReplayPlan {
    UpToDate {
        snapshot_generation: SnapshotGeneration,
    },
    Apply {
        snapshot_generation: SnapshotGeneration,
        first_sequence: UpdateSequenceNumber,
        last_sequence: UpdateSequenceNumber,
        target_generation: SnapshotGeneration,
        entry_count: usize,
    },
}

pub fn plan_update_log_replay(
    snapshot_generation: SnapshotGeneration,
    entries: &[UpdateLogEntry],
) -> Result<UpdateLogReplayPlan, UpdateLogValidationError> {
    validate_update_log_entries(entries)?;

    let mut applicable = entries
        .iter()
        .filter(|entry| entry.snapshot_generation() > snapshot_generation);
    let Some(first) = applicable.next() else {
        return Ok(UpdateLogReplayPlan::UpToDate {
            snapshot_generation,
        });
    };

    let first_sequence = first.sequence();
    let mut last_sequence = first.sequence();
    let mut target_generation = first.snapshot_generation();
    let mut entry_count = 1_usize;

    for entry in applicable {
        last_sequence = entry.sequence();
        if entry.snapshot_generation() > target_generation {
            target_generation = entry.snapshot_generation();
        }
        entry_count += 1;
    }

    Ok(UpdateLogReplayPlan::Apply {
        snapshot_generation,
        first_sequence,
        last_sequence,
        target_generation,
        entry_count,
    })
}

/// Current journal metadata observed from the filesystem boundary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CurrentJournalState {
    volume_key: VolumeKey,
    journal_id: u64,
    first_usn: i64,
    next_usn: i64,
}

impl CurrentJournalState {
    #[must_use]
    pub const fn new(
        volume_key: VolumeKey,
        journal_id: u64,
        first_usn: i64,
        next_usn: i64,
    ) -> Self {
        Self {
            volume_key,
            journal_id,
            first_usn,
            next_usn,
        }
    }

    #[must_use]
    pub const fn volume_key(&self) -> &VolumeKey {
        &self.volume_key
    }

    #[must_use]
    pub const fn journal_id(&self) -> u64 {
        self.journal_id
    }

    #[must_use]
    pub const fn first_usn(&self) -> i64 {
        self.first_usn
    }

    #[must_use]
    pub const fn next_usn(&self) -> i64 {
        self.next_usn
    }
}

/// Phase 05 replay start decision after comparing a stored checkpoint to the current journal.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JournalReplayStartDecision {
    UpToDate { checkpoint: JournalCheckpoint },
    Replay { from_usn: i64, to_usn: i64 },
    Dirty(DirtyVolumeState),
}

#[must_use]
pub fn plan_journal_replay_from_checkpoint(
    checkpoint: &JournalCheckpoint,
    current: &CurrentJournalState,
) -> JournalReplayStartDecision {
    if checkpoint.volume_key() != current.volume_key()
        || checkpoint.journal_id() != current.journal_id()
    {
        return JournalReplayStartDecision::Dirty(DirtyVolumeState::new(
            checkpoint.volume_key().clone(),
            DirtyVolumeReason::RebuildRequired,
            Some(checkpoint.clone()),
        ));
    }

    if checkpoint.next_usn() < current.first_usn() {
        return JournalReplayStartDecision::Dirty(DirtyVolumeState::new(
            checkpoint.volume_key().clone(),
            DirtyVolumeReason::UntrustedCheckpoint,
            Some(checkpoint.clone()),
        ));
    }

    if checkpoint.next_usn() >= current.next_usn() {
        return JournalReplayStartDecision::UpToDate {
            checkpoint: checkpoint.clone(),
        };
    }

    JournalReplayStartDecision::Replay {
        from_usn: checkpoint.next_usn(),
        to_usn: current.next_usn(),
    }
}

/// Phase 05 journal replay record kind after OS-specific record parsing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JournalReplayRecordKind {
    Create {
        metadata: ItemMetadata,
    },
    Delete {
        identity: FileIdentity,
    },
    Rename {
        identity: FileIdentity,
        new_name: String,
    },
    Move {
        identity: FileIdentity,
        new_parent_file_key: Option<FileKey>,
    },
    Metadata {
        identity: FileIdentity,
        size_bytes: u64,
        timestamps: ItemTimestamps,
        attributes: u32,
    },
}

/// Project-owned replay record with the USN used for restart catch-up idempotence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalReplayRecord {
    usn: i64,
    kind: JournalReplayRecordKind,
}

impl JournalReplayRecord {
    #[must_use]
    pub const fn create(usn: i64, metadata: ItemMetadata) -> Self {
        Self {
            usn,
            kind: JournalReplayRecordKind::Create { metadata },
        }
    }

    #[must_use]
    pub const fn delete(usn: i64, identity: FileIdentity) -> Self {
        Self {
            usn,
            kind: JournalReplayRecordKind::Delete { identity },
        }
    }

    #[must_use]
    pub fn rename(usn: i64, identity: FileIdentity, new_name: impl Into<String>) -> Self {
        Self {
            usn,
            kind: JournalReplayRecordKind::Rename {
                identity,
                new_name: new_name.into(),
            },
        }
    }

    #[must_use]
    pub const fn move_to(
        usn: i64,
        identity: FileIdentity,
        new_parent_file_key: Option<FileKey>,
    ) -> Self {
        Self {
            usn,
            kind: JournalReplayRecordKind::Move {
                identity,
                new_parent_file_key,
            },
        }
    }

    #[must_use]
    pub const fn metadata(
        usn: i64,
        identity: FileIdentity,
        size_bytes: u64,
        timestamps: ItemTimestamps,
        attributes: u32,
    ) -> Self {
        Self {
            usn,
            kind: JournalReplayRecordKind::Metadata {
                identity,
                size_bytes,
                timestamps,
                attributes,
            },
        }
    }

    #[must_use]
    pub const fn usn(&self) -> i64 {
        self.usn
    }

    #[must_use]
    pub const fn kind(&self) -> &JournalReplayRecordKind {
        &self.kind
    }
}

/// Bounded replay batch from one durable checkpoint to a target checkpoint.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalReplayBatch {
    starting_checkpoint: JournalCheckpoint,
    target_checkpoint: JournalCheckpoint,
    target_generation: SnapshotGeneration,
    records: Vec<JournalReplayRecord>,
}

impl JournalReplayBatch {
    #[must_use]
    pub fn new(
        starting_checkpoint: JournalCheckpoint,
        target_checkpoint: JournalCheckpoint,
        target_generation: SnapshotGeneration,
        records: Vec<JournalReplayRecord>,
    ) -> Self {
        Self {
            starting_checkpoint,
            target_checkpoint,
            target_generation,
            records,
        }
    }

    #[must_use]
    pub const fn starting_checkpoint(&self) -> &JournalCheckpoint {
        &self.starting_checkpoint
    }

    #[must_use]
    pub const fn target_checkpoint(&self) -> &JournalCheckpoint {
        &self.target_checkpoint
    }

    #[must_use]
    pub const fn target_generation(&self) -> SnapshotGeneration {
        self.target_generation
    }

    #[must_use]
    pub fn records(&self) -> &[JournalReplayRecord] {
        &self.records
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JournalReplayApplyResult {
    UpToDate {
        checkpoint: JournalCheckpoint,
    },
    Applied {
        applied_records: usize,
        target_generation: SnapshotGeneration,
        checkpoint: JournalCheckpoint,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JournalReplayRequest {
    pub from_usn: i64,
    pub to_usn: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum JournalReplayCycleOutcome {
    UpToDate { checkpoint: JournalCheckpoint },
    Dirty(DirtyVolumeState),
    Applied(JournalReplayApplyResult),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JournalReplayError {
    JournalMismatch,
    NonMonotonicRecordUsn {
        previous: i64,
        current: i64,
    },
    DuplicateItemIdentity {
        identity: FileIdentity,
    },
    DuplicateItemId {
        item_id: ItemId,
    },
    MissingItemIdentity {
        identity: FileIdentity,
    },
    MissingMetadataRow {
        item_id: ItemId,
        identity: FileIdentity,
    },
}

pub fn run_journal_replay_cycle<F>(
    model: &mut MutableSnapshotModel,
    checkpoint: &JournalCheckpoint,
    current: &CurrentJournalState,
    target_generation: SnapshotGeneration,
    fetch_batch: F,
) -> Result<JournalReplayCycleOutcome, JournalReplayError>
where
    F: FnOnce(JournalReplayRequest) -> JournalReplayBatch,
{
    match plan_journal_replay_from_checkpoint(checkpoint, current) {
        JournalReplayStartDecision::UpToDate { checkpoint } => {
            Ok(JournalReplayCycleOutcome::UpToDate { checkpoint })
        }
        JournalReplayStartDecision::Dirty(state) => Ok(JournalReplayCycleOutcome::Dirty(state)),
        JournalReplayStartDecision::Replay { from_usn, to_usn } => {
            let batch = fetch_batch(JournalReplayRequest { from_usn, to_usn });
            let mut batch = batch;
            if batch.target_generation() != target_generation {
                batch.target_generation = target_generation;
            }
            model
                .apply_journal_replay_batch(&batch)
                .map(JournalReplayCycleOutcome::Applied)
        }
    }
}

/// Mutable in-memory snapshot rows after applying a validated update log.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MutableSnapshotModel {
    generation: SnapshotGeneration,
    item_rows: Vec<ItemRecord>,
    metadata_rows: Vec<ItemMetadata>,
    last_checkpoint: Option<JournalCheckpoint>,
}

impl MutableSnapshotModel {
    #[must_use]
    pub fn new(
        generation: SnapshotGeneration,
        item_rows: Vec<ItemRecord>,
        metadata_rows: Vec<ItemMetadata>,
    ) -> Self {
        Self {
            generation,
            item_rows,
            metadata_rows,
            last_checkpoint: None,
        }
    }

    #[must_use]
    pub fn with_checkpoint(
        generation: SnapshotGeneration,
        item_rows: Vec<ItemRecord>,
        metadata_rows: Vec<ItemMetadata>,
        last_checkpoint: Option<JournalCheckpoint>,
    ) -> Self {
        Self {
            generation,
            item_rows,
            metadata_rows,
            last_checkpoint,
        }
    }

    #[must_use]
    pub const fn generation(&self) -> SnapshotGeneration {
        self.generation
    }

    #[must_use]
    pub fn item_rows(&self) -> &[ItemRecord] {
        &self.item_rows
    }

    #[must_use]
    pub fn metadata_rows(&self) -> &[ItemMetadata] {
        &self.metadata_rows
    }

    #[must_use]
    pub const fn last_checkpoint(&self) -> Option<&JournalCheckpoint> {
        self.last_checkpoint.as_ref()
    }

    pub fn metadata_for_identity(
        &self,
        identity: FileIdentity,
    ) -> Result<&ItemMetadata, SnapshotReplayError> {
        let item_id = self.item_id_for_identity(identity)?;
        let index = self
            .metadata_index_for_item_id(item_id)
            .ok_or(SnapshotReplayError::MissingMetadataRow { item_id, identity })?;
        Ok(&self.metadata_rows[index])
    }

    pub fn apply_update_log_entries(
        &mut self,
        entries: &[UpdateLogEntry],
    ) -> Result<UpdateLogReplayPlan, SnapshotReplayError> {
        let plan = plan_update_log_replay(self.generation, entries)
            .map_err(SnapshotReplayError::UpdateLogValidation)?;
        let UpdateLogReplayPlan::Apply {
            target_generation, ..
        } = plan
        else {
            return Ok(plan);
        };

        let mut next = self.clone();
        for entry in entries
            .iter()
            .filter(|entry| entry.snapshot_generation() > self.generation)
        {
            next.apply_entry(entry)?;
        }
        next.generation = target_generation;
        *self = next;
        Ok(plan)
    }

    pub fn apply_journal_replay_batch(
        &mut self,
        batch: &JournalReplayBatch,
    ) -> Result<JournalReplayApplyResult, JournalReplayError> {
        validate_journal_replay_batch(batch)?;
        self.validate_journal_replay_checkpoint(batch)?;

        let effective_next_usn = self.last_checkpoint.as_ref().map_or(
            batch.starting_checkpoint().next_usn(),
            JournalCheckpoint::next_usn,
        );
        if effective_next_usn >= batch.target_checkpoint().next_usn() {
            return Ok(JournalReplayApplyResult::UpToDate {
                checkpoint: batch.target_checkpoint().clone(),
            });
        }

        let mut next = self.clone();
        let mut applied_records = 0_usize;
        for record in batch
            .records()
            .iter()
            .filter(|record| record.usn() >= effective_next_usn)
        {
            next.apply_journal_record(record)?;
            applied_records += 1;
        }

        next.generation = batch.target_generation();
        next.last_checkpoint = Some(batch.target_checkpoint().clone());
        *self = next;

        Ok(JournalReplayApplyResult::Applied {
            applied_records,
            target_generation: batch.target_generation(),
            checkpoint: batch.target_checkpoint().clone(),
        })
    }

    fn apply_entry(&mut self, entry: &UpdateLogEntry) -> Result<(), SnapshotReplayError> {
        match entry.kind() {
            UpdateLogEntryKind::Upsert => {
                let index = self.metadata_index_for_entry_identity(entry)?;
                let row = self.metadata_rows[index].clone();
                self.metadata_rows[index] = metadata_with_lifecycle(row, ItemLifecycle::Dirty);
                Ok(())
            }
            UpdateLogEntryKind::Tombstone => {
                let index = self.metadata_index_for_entry_identity(entry)?;
                let row = self.metadata_rows[index].clone();
                self.metadata_rows[index] = metadata_with_lifecycle(row, ItemLifecycle::Tombstoned);
                Ok(())
            }
            UpdateLogEntryKind::Rename {
                new_parent_file_key,
                new_name,
            } => {
                let index = self.metadata_index_for_entry_identity(entry)?;
                let row = self.metadata_rows[index].clone();
                self.metadata_rows[index] =
                    metadata_with_parent_and_name(row, *new_parent_file_key, new_name.clone());
                Ok(())
            }
            UpdateLogEntryKind::CheckpointBoundary { checkpoint } => {
                self.last_checkpoint = Some(checkpoint.clone());
                Ok(())
            }
        }
    }

    fn apply_journal_record(
        &mut self,
        record: &JournalReplayRecord,
    ) -> Result<(), JournalReplayError> {
        match record.kind() {
            JournalReplayRecordKind::Create { metadata } => {
                let identity = FileIdentity::new(metadata.volume_id(), metadata.file_key());
                if self.item_rows.iter().any(|row| row.identity() == identity) {
                    return Err(JournalReplayError::DuplicateItemIdentity { identity });
                }
                if self
                    .metadata_rows
                    .iter()
                    .any(|row| row.item_id() == metadata.item_id())
                {
                    return Err(JournalReplayError::DuplicateItemId {
                        item_id: metadata.item_id(),
                    });
                }
                self.item_rows
                    .push(ItemRecord::new(metadata.item_id(), identity));
                self.metadata_rows.push(metadata.clone());
                Ok(())
            }
            JournalReplayRecordKind::Delete { identity } => {
                let index = self.metadata_index_for_identity(*identity)?;
                let row = self.metadata_rows[index].clone();
                self.metadata_rows[index] = metadata_with_lifecycle(row, ItemLifecycle::Tombstoned);
                Ok(())
            }
            JournalReplayRecordKind::Rename { identity, new_name } => {
                let index = self.metadata_index_for_identity(*identity)?;
                let row = self.metadata_rows[index].clone();
                self.metadata_rows[index] =
                    metadata_with_name_and_lifecycle(row, new_name.clone(), ItemLifecycle::Dirty);
                Ok(())
            }
            JournalReplayRecordKind::Move {
                identity,
                new_parent_file_key,
            } => {
                let index = self.metadata_index_for_identity(*identity)?;
                let row = self.metadata_rows[index].clone();
                self.metadata_rows[index] = metadata_with_parent_and_lifecycle(
                    row,
                    *new_parent_file_key,
                    ItemLifecycle::Dirty,
                );
                Ok(())
            }
            JournalReplayRecordKind::Metadata {
                identity,
                size_bytes,
                timestamps,
                attributes,
            } => {
                let index = self.metadata_index_for_identity(*identity)?;
                let row = self.metadata_rows[index].clone();
                self.metadata_rows[index] = metadata_with_size_timestamps_attributes(
                    row,
                    *size_bytes,
                    *timestamps,
                    *attributes,
                    ItemLifecycle::Dirty,
                );
                Ok(())
            }
        }
    }

    fn validate_journal_replay_checkpoint(
        &self,
        batch: &JournalReplayBatch,
    ) -> Result<(), JournalReplayError> {
        if batch.starting_checkpoint().volume_key() != batch.target_checkpoint().volume_key()
            || batch.starting_checkpoint().journal_id() != batch.target_checkpoint().journal_id()
        {
            return Err(JournalReplayError::JournalMismatch);
        }

        if let Some(checkpoint) = &self.last_checkpoint {
            if checkpoint.volume_key() != batch.target_checkpoint().volume_key()
                || checkpoint.journal_id() != batch.target_checkpoint().journal_id()
            {
                return Err(JournalReplayError::JournalMismatch);
            }
        }

        Ok(())
    }

    fn metadata_index_for_entry_identity(
        &self,
        entry: &UpdateLogEntry,
    ) -> Result<usize, SnapshotReplayError> {
        let identity = entry
            .item_identity()
            .ok_or(SnapshotReplayError::MissingEntryIdentity {
                class: entry.class(),
            })?;
        let item_id = self.item_id_for_identity(identity)?;
        self.metadata_index_for_item_id(item_id)
            .ok_or(SnapshotReplayError::MissingMetadataRow { item_id, identity })
    }

    fn metadata_index_for_identity(
        &self,
        identity: FileIdentity,
    ) -> Result<usize, JournalReplayError> {
        let item_id = self
            .item_rows
            .iter()
            .find(|row| row.identity() == identity)
            .map(|row| row.item_id())
            .ok_or(JournalReplayError::MissingItemIdentity { identity })?;
        self.metadata_index_for_item_id(item_id)
            .ok_or(JournalReplayError::MissingMetadataRow { item_id, identity })
    }

    fn item_id_for_identity(&self, identity: FileIdentity) -> Result<ItemId, SnapshotReplayError> {
        self.item_rows
            .iter()
            .find(|row| row.identity() == identity)
            .map(|row| row.item_id())
            .ok_or(SnapshotReplayError::MissingItemIdentity { identity })
    }

    fn metadata_index_for_item_id(&self, item_id: ItemId) -> Option<usize> {
        self.metadata_rows
            .iter()
            .position(|row| row.item_id() == item_id)
    }
}

fn validate_journal_replay_batch(batch: &JournalReplayBatch) -> Result<(), JournalReplayError> {
    let mut previous = None;
    for record in batch.records() {
        if let Some(previous) = previous {
            if record.usn() <= previous {
                return Err(JournalReplayError::NonMonotonicRecordUsn {
                    previous,
                    current: record.usn(),
                });
            }
        }
        previous = Some(record.usn());
    }

    Ok(())
}

/// Pure mutable replay failures before integrating with the filesystem store.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotReplayError {
    UpdateLogValidation(UpdateLogValidationError),
    MissingEntryIdentity {
        class: UpdateLogEntryClass,
    },
    MissingItemIdentity {
        identity: FileIdentity,
    },
    MissingMetadataRow {
        item_id: ItemId,
        identity: FileIdentity,
    },
}

fn metadata_with_lifecycle(row: ItemMetadata, lifecycle: ItemLifecycle) -> ItemMetadata {
    ItemMetadata::new(ItemMetadataInput {
        item_id: row.item_id(),
        volume_id: row.volume_id(),
        file_key: row.file_key(),
        parent_file_key: row.parent_file_key(),
        name: row.name().to_owned(),
        kind: row.kind(),
        size_bytes: row.size_bytes(),
        timestamps: row.timestamps(),
        attributes: row.attributes(),
        lifecycle,
    })
}

fn metadata_with_parent_and_name(
    row: ItemMetadata,
    parent_file_key: Option<FileKey>,
    name: String,
) -> ItemMetadata {
    ItemMetadata::new(ItemMetadataInput {
        item_id: row.item_id(),
        volume_id: row.volume_id(),
        file_key: row.file_key(),
        parent_file_key,
        name,
        kind: row.kind(),
        size_bytes: row.size_bytes(),
        timestamps: row.timestamps(),
        attributes: row.attributes(),
        lifecycle: row.lifecycle(),
    })
}

fn metadata_with_name_and_lifecycle(
    row: ItemMetadata,
    name: String,
    lifecycle: ItemLifecycle,
) -> ItemMetadata {
    ItemMetadata::new(ItemMetadataInput {
        item_id: row.item_id(),
        volume_id: row.volume_id(),
        file_key: row.file_key(),
        parent_file_key: row.parent_file_key(),
        name,
        kind: row.kind(),
        size_bytes: row.size_bytes(),
        timestamps: row.timestamps(),
        attributes: row.attributes(),
        lifecycle,
    })
}

fn metadata_with_parent_and_lifecycle(
    row: ItemMetadata,
    parent_file_key: Option<FileKey>,
    lifecycle: ItemLifecycle,
) -> ItemMetadata {
    ItemMetadata::new(ItemMetadataInput {
        item_id: row.item_id(),
        volume_id: row.volume_id(),
        file_key: row.file_key(),
        parent_file_key,
        name: row.name().to_owned(),
        kind: row.kind(),
        size_bytes: row.size_bytes(),
        timestamps: row.timestamps(),
        attributes: row.attributes(),
        lifecycle,
    })
}

fn metadata_with_size_timestamps_attributes(
    row: ItemMetadata,
    size_bytes: u64,
    timestamps: ItemTimestamps,
    attributes: u32,
    lifecycle: ItemLifecycle,
) -> ItemMetadata {
    ItemMetadata::new(ItemMetadataInput {
        item_id: row.item_id(),
        volume_id: row.volume_id(),
        file_key: row.file_key(),
        parent_file_key: row.parent_file_key(),
        name: row.name().to_owned(),
        kind: row.kind(),
        size_bytes,
        timestamps,
        attributes,
        lifecycle,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_id_roundtrips_raw_value() {
        let id = ItemId::new(42);
        assert_eq!(id.get(), 42);
    }

    #[test]
    fn volume_id_roundtrips_raw_value() {
        let id = VolumeId::new(7);
        assert_eq!(id.get(), 7);
    }

    #[test]
    fn file_key_supports_ntfs_and_refs_shapes() {
        assert_eq!(FileKey::Ntfs64(5), FileKey::Ntfs64(5));
        assert_eq!(FileKey::Refs128(9), FileKey::Refs128(9));
        assert_eq!(
            FileKey::FileId128([0xAB; 16]),
            FileKey::FileId128([0xAB; 16])
        );
    }

    #[test]
    fn volume_key_exposes_borrowed_value() {
        let key = VolumeKey::new("volume-guid");
        assert_eq!(key.as_str(), "volume-guid");
    }

    #[test]
    fn item_metadata_owns_identity_and_row_values() {
        let metadata = ItemMetadata::new(ItemMetadataInput {
            item_id: ItemId::new(11),
            volume_id: VolumeId::new(3),
            file_key: FileKey::Ntfs64(42),
            parent_file_key: Some(FileKey::Ntfs64(5)),
            name: "report.txt".to_owned(),
            kind: ItemKind::File,
            size_bytes: 4096,
            timestamps: ItemTimestamps::new(10, 20, 30, 40),
            attributes: 0x20,
            lifecycle: ItemLifecycle::Active,
        });

        assert_eq!(metadata.item_id(), ItemId::new(11));
        assert_eq!(metadata.volume_id(), VolumeId::new(3));
        assert_eq!(metadata.file_key(), FileKey::Ntfs64(42));
        assert_eq!(metadata.parent_file_key(), Some(FileKey::Ntfs64(5)));
        assert_eq!(metadata.name(), "report.txt");
        assert_eq!(metadata.kind(), ItemKind::File);
        assert_eq!(metadata.size_bytes(), 4096);
        assert_eq!(metadata.timestamps(), ItemTimestamps::new(10, 20, 30, 40));
        assert_eq!(metadata.attributes(), 0x20);
        assert_eq!(metadata.lifecycle(), ItemLifecycle::Active);
    }

    #[test]
    fn item_kind_and_lifecycle_cover_deferred_index_states() {
        let directory = ItemKind::Directory;
        let other = ItemKind::Other;
        let tombstoned = ItemLifecycle::Tombstoned;
        let dirty = ItemLifecycle::Dirty;
        let unknown = ItemLifecycle::Unknown;

        assert!(matches!(directory, ItemKind::Directory));
        assert!(matches!(other, ItemKind::Other));
        assert!(matches!(tombstoned, ItemLifecycle::Tombstoned));
        assert!(matches!(dirty, ItemLifecycle::Dirty));
        assert!(matches!(unknown, ItemLifecycle::Unknown));
    }

    #[test]
    fn journal_checkpoint_identifies_volume_journal_and_boundary() {
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("volume-a"), 77, 1234);

        assert_eq!(checkpoint.volume_key().as_str(), "volume-a");
        assert_eq!(checkpoint.journal_id(), 77);
        assert_eq!(checkpoint.next_usn(), 1234);
    }

    #[test]
    fn dirty_volume_state_records_rebuild_reason_and_last_checkpoint() {
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("volume-b"), 88, 9000);
        let state = DirtyVolumeState::new(
            VolumeKey::new("volume-b"),
            DirtyVolumeReason::UntrustedCheckpoint,
            Some(checkpoint.clone()),
        );

        assert_eq!(state.volume_key().as_str(), "volume-b");
        assert_eq!(state.reason(), DirtyVolumeReason::UntrustedCheckpoint);
        assert_eq!(state.last_checkpoint(), Some(&checkpoint));

        let rebuild_reason = DirtyVolumeReason::RebuildRequired;
        assert!(matches!(rebuild_reason, DirtyVolumeReason::RebuildRequired));
    }

    #[test]
    fn snapshot_manifest_records_schema_generation_and_checkpoint() {
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("volume-c"), 99, 7000);
        let manifest = SnapshotManifest::new(
            SnapshotSchemaVersion::new(1),
            SnapshotGeneration::new(12),
            vec![checkpoint.clone()],
        );

        assert_eq!(manifest.schema_version(), SnapshotSchemaVersion::new(1));
        assert_eq!(manifest.generation(), SnapshotGeneration::new(12));
        assert_eq!(manifest.journal_checkpoints(), &[checkpoint]);
    }

    #[test]
    fn snapshot_layout_identity_records_schema_and_generation() {
        let identity =
            SnapshotLayoutIdentity::new(SnapshotSchemaVersion::new(1), SnapshotGeneration::new(42));

        assert_eq!(identity.schema_version(), SnapshotSchemaVersion::new(1));
        assert_eq!(identity.generation(), SnapshotGeneration::new(42));
    }

    #[test]
    fn snapshot_manifest_validates_required_unique_segments() {
        let manifest =
            manifest_with_segments(SnapshotSchemaVersion::new(1), 7, required_segments(7));

        assert_eq!(manifest.validate(SnapshotSchemaVersion::new(1)), Ok(()));
        assert_eq!(
            manifest
                .segments()
                .iter()
                .map(|segment| segment.descriptor().kind())
                .collect::<Vec<_>>(),
            vec![
                SnapshotSegmentKind::Items,
                SnapshotSegmentKind::Names,
                SnapshotSegmentKind::Volumes,
                SnapshotSegmentKind::Metadata,
            ]
        );
    }

    #[test]
    fn snapshot_manifest_rejects_missing_duplicate_or_mismatched_segments() {
        let missing_metadata = manifest_with_segments(
            SnapshotSchemaVersion::new(1),
            7,
            vec![
                segment(SnapshotSegmentKind::Items, 7, "items.seg"),
                segment(SnapshotSegmentKind::Names, 7, "names.seg"),
                segment(SnapshotSegmentKind::Volumes, 7, "volumes.seg"),
            ],
        );
        assert_eq!(
            missing_metadata
                .validate(SnapshotSchemaVersion::new(1))
                .unwrap_err(),
            SnapshotManifestError::MissingRequiredSegment(SnapshotSegmentKind::Metadata)
        );

        let duplicate_names = manifest_with_segments(
            SnapshotSchemaVersion::new(1),
            7,
            vec![
                segment(SnapshotSegmentKind::Items, 7, "items.seg"),
                segment(SnapshotSegmentKind::Names, 7, "names-a.seg"),
                segment(SnapshotSegmentKind::Names, 7, "names-b.seg"),
                segment(SnapshotSegmentKind::Volumes, 7, "volumes.seg"),
                segment(SnapshotSegmentKind::Metadata, 7, "metadata.seg"),
            ],
        );
        assert_eq!(
            duplicate_names
                .validate(SnapshotSchemaVersion::new(1))
                .unwrap_err(),
            SnapshotManifestError::DuplicateSegment(SnapshotSegmentKind::Names)
        );

        let mismatched_schema =
            manifest_with_segments(SnapshotSchemaVersion::new(2), 7, required_segments(7));
        assert_eq!(
            mismatched_schema
                .validate(SnapshotSchemaVersion::new(1))
                .unwrap_err(),
            SnapshotManifestError::SchemaMismatch {
                expected: SnapshotSchemaVersion::new(1),
                actual: SnapshotSchemaVersion::new(2),
            }
        );
    }

    #[test]
    fn snapshot_manifest_reports_corrupt_segment_metadata() {
        let empty_segment_name = manifest_with_segments(
            SnapshotSchemaVersion::new(1),
            7,
            vec![
                segment(SnapshotSegmentKind::Items, 7, ""),
                segment(SnapshotSegmentKind::Names, 7, "names.seg"),
                segment(SnapshotSegmentKind::Volumes, 7, "volumes.seg"),
                segment(SnapshotSegmentKind::Metadata, 7, "metadata.seg"),
            ],
        );
        assert_eq!(
            empty_segment_name
                .validate(SnapshotSchemaVersion::new(1))
                .unwrap_err(),
            SnapshotManifestError::CorruptManifest(CorruptManifestReason::EmptySegmentName(
                SnapshotSegmentKind::Items
            ))
        );

        let wrong_generation = manifest_with_segments(
            SnapshotSchemaVersion::new(1),
            7,
            vec![
                segment(SnapshotSegmentKind::Items, 6, "items.seg"),
                segment(SnapshotSegmentKind::Names, 7, "names.seg"),
                segment(SnapshotSegmentKind::Volumes, 7, "volumes.seg"),
                segment(SnapshotSegmentKind::Metadata, 7, "metadata.seg"),
            ],
        );
        assert_eq!(
            wrong_generation
                .validate(SnapshotSchemaVersion::new(1))
                .unwrap_err(),
            SnapshotManifestError::CorruptManifest(
                CorruptManifestReason::SegmentGenerationMismatch {
                    kind: SnapshotSegmentKind::Items,
                    expected: SnapshotGeneration::new(7),
                    actual: SnapshotGeneration::new(6),
                }
            )
        );
    }

    #[test]
    fn manifest_segment_validation_accepts_matching_borrowed_segment_bytes() {
        let expected_schema = SnapshotSchemaVersion::new(1);
        let manifest = manifest_with_segments(expected_schema, 7, required_segments(7));
        let generation = SnapshotGeneration::new(7);
        let format_version = SegmentFormatVersion::new(1);
        let items = encode_test_snapshot_segment(
            SnapshotSegmentKind::Items,
            generation,
            format_version,
            &encode_item_segment_rows(&[]).expect("item rows encode"),
        );
        let names = encode_test_snapshot_segment(
            SnapshotSegmentKind::Names,
            generation,
            format_version,
            &encode_name_table_segment_rows(&NameTable::new()),
        );
        let volumes = encode_test_snapshot_segment(
            SnapshotSegmentKind::Volumes,
            generation,
            format_version,
            &encode_volume_table_segment_rows(&VolumeTable::new()),
        );
        let metadata = encode_test_snapshot_segment(
            SnapshotSegmentKind::Metadata,
            generation,
            format_version,
            &encode_metadata_segment_rows(&[]).expect("metadata rows encode"),
        );

        assert_eq!(
            validate_snapshot_manifest_segments(
                &manifest,
                expected_schema,
                vec![
                    items.as_slice(),
                    names.as_slice(),
                    volumes.as_slice(),
                    metadata.as_slice(),
                ],
            ),
            Ok(())
        );
    }

    #[test]
    fn manifest_segment_validation_applies_manifest_validation_before_decoding() {
        let manifest =
            manifest_with_segments(SnapshotSchemaVersion::new(2), 7, required_segments(7));

        assert_eq!(
            validate_snapshot_manifest_segments(
                &manifest,
                SnapshotSchemaVersion::new(1),
                vec![&[][..]],
            )
            .unwrap_err(),
            SnapshotManifestSegmentValidationError::Manifest(
                SnapshotManifestError::SchemaMismatch {
                    expected: SnapshotSchemaVersion::new(1),
                    actual: SnapshotSchemaVersion::new(2),
                }
            )
        );
    }

    #[test]
    fn manifest_segment_validation_rejects_missing_duplicate_and_malformed_segment_bytes() {
        let expected_schema = SnapshotSchemaVersion::new(1);
        let manifest = manifest_with_segments(expected_schema, 7, required_segments(7));
        let generation = SnapshotGeneration::new(7);
        let format_version = SegmentFormatVersion::new(1);
        let items = encode_test_snapshot_segment(
            SnapshotSegmentKind::Items,
            generation,
            format_version,
            &encode_item_segment_rows(&[]).expect("item rows encode"),
        );
        let names = encode_test_snapshot_segment(
            SnapshotSegmentKind::Names,
            generation,
            format_version,
            &encode_name_table_segment_rows(&NameTable::new()),
        );
        let volumes = encode_test_snapshot_segment(
            SnapshotSegmentKind::Volumes,
            generation,
            format_version,
            &encode_volume_table_segment_rows(&VolumeTable::new()),
        );

        assert_eq!(
            validate_snapshot_manifest_segments(
                &manifest,
                expected_schema,
                vec![items.as_slice(), names.as_slice(), volumes.as_slice()],
            )
            .unwrap_err(),
            SnapshotManifestSegmentValidationError::MissingSegmentBytes(
                SnapshotSegmentKind::Metadata
            )
        );
        assert_eq!(
            validate_snapshot_manifest_segments(
                &manifest,
                expected_schema,
                vec![
                    items.as_slice(),
                    names.as_slice(),
                    names.as_slice(),
                    volumes.as_slice(),
                ],
            )
            .unwrap_err(),
            SnapshotManifestSegmentValidationError::DuplicateSegmentBytes(
                SnapshotSegmentKind::Names
            )
        );
        assert_eq!(
            validate_snapshot_manifest_segments(&manifest, expected_schema, vec![&[][..]])
                .unwrap_err(),
            SnapshotManifestSegmentValidationError::SegmentBytes(
                SnapshotSegmentByteDecodeError::HeaderTooShort {
                    expected: SNAPSHOT_SEGMENT_BYTE_HEADER_LEN,
                    actual: 0,
                }
            )
        );
    }

    #[test]
    fn manifest_segment_validation_reports_descriptor_mismatch_by_kind() {
        let expected_schema = SnapshotSchemaVersion::new(1);
        let manifest = manifest_with_segments(expected_schema, 7, required_segments(7));
        let generation = SnapshotGeneration::new(7);
        let format_version = SegmentFormatVersion::new(1);
        let items = encode_test_snapshot_segment(
            SnapshotSegmentKind::Items,
            generation,
            format_version,
            &encode_item_segment_rows(&[]).expect("item rows encode"),
        );
        let names = encode_test_snapshot_segment(
            SnapshotSegmentKind::Names,
            SnapshotGeneration::new(8),
            SegmentFormatVersion::new(2),
            &encode_name_table_segment_rows(&NameTable::new()),
        );

        assert_eq!(
            validate_snapshot_manifest_segments(
                &manifest,
                expected_schema,
                vec![items.as_slice(), names.as_slice()],
            )
            .unwrap_err(),
            SnapshotManifestSegmentValidationError::DescriptorMismatch {
                kind: SnapshotSegmentKind::Names,
                expected: SnapshotSegmentDescriptor::new(
                    SnapshotSegmentKind::Names,
                    SnapshotGeneration::new(7),
                    SegmentFormatVersion::new(1),
                ),
                actual: SnapshotSegmentDescriptor::new(
                    SnapshotSegmentKind::Names,
                    SnapshotGeneration::new(8),
                    SegmentFormatVersion::new(2),
                ),
            }
        );
    }

    #[test]
    fn checkpoint_durability_requires_checkpoint_generation_not_newer_than_snapshot() {
        assert!(
            CheckpointDurability::new(SnapshotGeneration::new(7), SnapshotGeneration::new(7))
                .is_durable()
        );
        assert!(
            CheckpointDurability::new(SnapshotGeneration::new(6), SnapshotGeneration::new(7))
                .is_durable()
        );
        assert!(
            !CheckpointDurability::new(SnapshotGeneration::new(8), SnapshotGeneration::new(7))
                .is_durable()
        );
    }

    #[test]
    fn recovery_prefers_valid_current_then_last_known_good_then_rebuild() {
        let expected_schema = SnapshotSchemaVersion::new(1);
        let current = manifest_with_segments(expected_schema, 8, required_segments(8));
        let last_known_good = manifest_with_segments(expected_schema, 7, required_segments(7));

        assert_eq!(
            choose_snapshot_for_recovery(Some(&current), Some(&last_known_good), expected_schema),
            SnapshotRecoveryDecision::UseCurrent(SnapshotGeneration::new(8))
        );

        let corrupt_current = manifest_with_segments(
            expected_schema,
            8,
            vec![
                segment(SnapshotSegmentKind::Items, 8, ""),
                segment(SnapshotSegmentKind::Names, 8, "names.seg"),
                segment(SnapshotSegmentKind::Volumes, 8, "volumes.seg"),
                segment(SnapshotSegmentKind::Metadata, 8, "metadata.seg"),
            ],
        );
        assert_eq!(
            choose_snapshot_for_recovery(
                Some(&corrupt_current),
                Some(&last_known_good),
                expected_schema,
            ),
            SnapshotRecoveryDecision::UseLastKnownGood(SnapshotGeneration::new(7))
        );

        assert_eq!(
            choose_snapshot_for_recovery(Some(&corrupt_current), None, expected_schema),
            SnapshotRecoveryDecision::Rebuild
        );
    }

    #[test]
    fn commit_protocol_orders_staged_durable_pending_and_current_generations() {
        let expected_schema = SnapshotSchemaVersion::new(1);
        let manifest = manifest_with_segments(expected_schema, 6, required_segments(6));
        let current = manifest_with_segments(expected_schema, 5, required_segments(5));
        let state = SnapshotCommitState::from_pointers(ManifestPointerSet::new(
            None,
            None,
            Some(current.generation()),
            Some(SnapshotGeneration::new(4)),
        ));

        assert_eq!(
            state
                .publish_pending(SnapshotGeneration::new(6))
                .unwrap_err(),
            SnapshotCommitError::ManifestGenerationNotDurable {
                requested: SnapshotGeneration::new(6),
                durable: None,
            }
        );

        let staged = state
            .stage_manifest(&manifest, expected_schema)
            .expect("valid newer manifest can be staged");
        assert_eq!(staged.pointers().staged(), Some(SnapshotGeneration::new(6)));

        assert_eq!(
            staged
                .stage_manifest(&current, expected_schema)
                .unwrap_err(),
            SnapshotCommitError::GenerationNotNewer {
                candidate: SnapshotGeneration::new(5),
                current: Some(SnapshotGeneration::new(5)),
            }
        );

        let durable = staged
            .mark_staged_manifest_durable(SnapshotGeneration::new(6))
            .expect("staged generation can become durable");
        assert_eq!(
            durable.durable_manifest_generation(),
            Some(SnapshotGeneration::new(6))
        );
        assert_eq!(durable.pointers().staged(), None);

        let pending = durable
            .publish_pending(SnapshotGeneration::new(6))
            .expect("durable generation can be published as pending");
        assert_eq!(
            pending.pointers().pending(),
            Some(SnapshotGeneration::new(6))
        );

        let committed = pending
            .promote_pending_to_current()
            .expect("pending generation can become current");
        assert_eq!(
            committed.pointers().current(),
            Some(SnapshotGeneration::new(6))
        );
        assert_eq!(
            committed.pointers().last_known_good(),
            Some(SnapshotGeneration::new(5))
        );
        assert_eq!(committed.pointers().pending(), None);
    }

    #[test]
    fn checkpoint_writes_wait_for_matching_durable_manifest_generation() {
        let state = SnapshotCommitState::new();
        assert_eq!(
            state.checkpoint_write_decision(SnapshotGeneration::new(6)),
            CheckpointWriteDecision::Blocked(CheckpointWriteBlocker::NoDurableManifest)
        );

        let durable_five = SnapshotCommitState::new()
            .stage_manifest(
                &manifest_with_segments(SnapshotSchemaVersion::new(1), 5, required_segments(5)),
                SnapshotSchemaVersion::new(1),
            )
            .unwrap()
            .mark_staged_manifest_durable(SnapshotGeneration::new(5))
            .unwrap();
        assert_eq!(
            durable_five.checkpoint_write_decision(SnapshotGeneration::new(6)),
            CheckpointWriteDecision::Blocked(
                CheckpointWriteBlocker::CheckpointAfterDurableManifest {
                    checkpoint: SnapshotGeneration::new(6),
                    durable_manifest: SnapshotGeneration::new(5),
                }
            )
        );
        assert_eq!(
            durable_five.checkpoint_write_decision(SnapshotGeneration::new(5)),
            CheckpointWriteDecision::Eligible
        );
    }

    #[test]
    fn update_log_entries_record_sequence_generation_identity_and_kind() {
        let identity = FileIdentity::new(VolumeId::new(2), FileKey::Ntfs64(44));
        let upsert = UpdateLogEntry::upsert(
            UpdateSequenceNumber::new(10),
            SnapshotGeneration::new(6),
            identity,
        );

        assert_eq!(upsert.sequence(), UpdateSequenceNumber::new(10));
        assert_eq!(upsert.snapshot_generation(), SnapshotGeneration::new(6));
        assert_eq!(upsert.item_identity(), Some(identity));
        assert_eq!(upsert.class(), UpdateLogEntryClass::Upsert);
        assert_eq!(upsert.kind(), &UpdateLogEntryKind::Upsert);

        let rename = UpdateLogEntry::rename(
            UpdateSequenceNumber::new(11),
            SnapshotGeneration::new(6),
            identity,
            Some(FileKey::Ntfs64(5)),
            "renamed.txt",
        );
        assert_eq!(rename.class(), UpdateLogEntryClass::Rename);
        assert_eq!(
            rename.kind(),
            &UpdateLogEntryKind::Rename {
                new_parent_file_key: Some(FileKey::Ntfs64(5)),
                new_name: "renamed.txt".to_owned(),
            }
        );

        let tombstone = UpdateLogEntry::tombstone(
            UpdateSequenceNumber::new(12),
            SnapshotGeneration::new(6),
            identity,
        );
        assert_eq!(tombstone.class(), UpdateLogEntryClass::Tombstone);

        let checkpoint = JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 12_345);
        let boundary = UpdateLogEntry::checkpoint_boundary(
            UpdateSequenceNumber::new(13),
            SnapshotGeneration::new(6),
            checkpoint.clone(),
        );
        assert_eq!(boundary.item_identity(), None);
        assert_eq!(boundary.class(), UpdateLogEntryClass::CheckpointBoundary);
        assert_eq!(
            boundary.kind(),
            &UpdateLogEntryKind::CheckpointBoundary { checkpoint }
        );
    }

    #[test]
    fn update_log_validation_requires_positive_strictly_increasing_sequences() {
        let identity = FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(10));
        let ordered = vec![
            UpdateLogEntry::upsert(
                UpdateSequenceNumber::new(1),
                SnapshotGeneration::new(5),
                identity,
            ),
            UpdateLogEntry::tombstone(
                UpdateSequenceNumber::new(3),
                SnapshotGeneration::new(5),
                identity,
            ),
        ];
        assert_eq!(validate_update_log_entries(&ordered), Ok(()));

        let zero = vec![UpdateLogEntry::upsert(
            UpdateSequenceNumber::new(0),
            SnapshotGeneration::new(5),
            identity,
        )];
        assert_eq!(
            validate_update_log_entries(&zero).unwrap_err(),
            UpdateLogValidationError::ZeroSequence
        );

        let duplicate = vec![
            UpdateLogEntry::upsert(
                UpdateSequenceNumber::new(2),
                SnapshotGeneration::new(5),
                identity,
            ),
            UpdateLogEntry::tombstone(
                UpdateSequenceNumber::new(2),
                SnapshotGeneration::new(5),
                identity,
            ),
        ];
        assert_eq!(
            validate_update_log_entries(&duplicate).unwrap_err(),
            UpdateLogValidationError::NonIncreasingSequence {
                previous: UpdateSequenceNumber::new(2),
                current: UpdateSequenceNumber::new(2),
            }
        );
    }

    #[test]
    fn update_log_checkpoint_boundaries_wait_for_durable_snapshot_generation() {
        let boundary = UpdateLogEntry::checkpoint_boundary(
            UpdateSequenceNumber::new(7),
            SnapshotGeneration::new(9),
            JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 12_345),
        );

        assert_eq!(
            validate_update_log_checkpoint_boundary(&boundary, None).unwrap_err(),
            UpdateLogValidationError::NoDurableSnapshotGeneration
        );
        assert_eq!(
            validate_update_log_checkpoint_boundary(&boundary, Some(SnapshotGeneration::new(8)))
                .unwrap_err(),
            UpdateLogValidationError::CheckpointBoundaryAfterDurableSnapshot {
                checkpoint: SnapshotGeneration::new(9),
                durable_snapshot: SnapshotGeneration::new(8),
            }
        );
        assert_eq!(
            validate_update_log_checkpoint_boundary(&boundary, Some(SnapshotGeneration::new(9))),
            Ok(())
        );

        let item_entry = UpdateLogEntry::upsert(
            UpdateSequenceNumber::new(8),
            SnapshotGeneration::new(9),
            FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(10)),
        );
        assert_eq!(
            validate_update_log_checkpoint_boundary(&item_entry, Some(SnapshotGeneration::new(9)))
                .unwrap_err(),
            UpdateLogValidationError::ExpectedCheckpointBoundary(UpdateLogEntryClass::Upsert)
        );
    }

    #[test]
    fn update_log_replay_plan_skips_entries_at_or_before_snapshot_generation() {
        let identity = FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(10));
        let entries = vec![
            UpdateLogEntry::upsert(
                UpdateSequenceNumber::new(1),
                SnapshotGeneration::new(5),
                identity,
            ),
            UpdateLogEntry::rename(
                UpdateSequenceNumber::new(2),
                SnapshotGeneration::new(6),
                identity,
                Some(FileKey::Ntfs64(5)),
                "renamed.txt",
            ),
            UpdateLogEntry::tombstone(
                UpdateSequenceNumber::new(3),
                SnapshotGeneration::new(7),
                identity,
            ),
        ];

        assert_eq!(
            plan_update_log_replay(SnapshotGeneration::new(5), &entries).unwrap(),
            UpdateLogReplayPlan::Apply {
                snapshot_generation: SnapshotGeneration::new(5),
                first_sequence: UpdateSequenceNumber::new(2),
                last_sequence: UpdateSequenceNumber::new(3),
                target_generation: SnapshotGeneration::new(7),
                entry_count: 2,
            }
        );
        assert_eq!(
            plan_update_log_replay(SnapshotGeneration::new(7), &entries).unwrap(),
            UpdateLogReplayPlan::UpToDate {
                snapshot_generation: SnapshotGeneration::new(7),
            }
        );

        let unordered = vec![
            UpdateLogEntry::upsert(
                UpdateSequenceNumber::new(2),
                SnapshotGeneration::new(5),
                identity,
            ),
            UpdateLogEntry::tombstone(
                UpdateSequenceNumber::new(1),
                SnapshotGeneration::new(6),
                identity,
            ),
        ];
        assert_eq!(
            plan_update_log_replay(SnapshotGeneration::new(5), &unordered).unwrap_err(),
            UpdateLogValidationError::NonIncreasingSequence {
                previous: UpdateSequenceNumber::new(2),
                current: UpdateSequenceNumber::new(1),
            }
        );
    }

    #[test]
    fn mutable_snapshot_replay_applies_item_updates_and_checkpoint_boundaries() {
        let volume_id = VolumeId::new(1);
        let alpha_identity = FileIdentity::new(volume_id, FileKey::Ntfs64(42));
        let beta_identity = FileIdentity::new(volume_id, FileKey::Ntfs64(43));
        let mut model = MutableSnapshotModel::new(
            SnapshotGeneration::new(10),
            vec![
                ItemRecord::new(ItemId::new(1), alpha_identity),
                ItemRecord::new(ItemId::new(2), beta_identity),
            ],
            vec![
                metadata_row(ItemMetadataInput {
                    item_id: ItemId::new(1),
                    volume_id,
                    file_key: FileKey::Ntfs64(42),
                    parent_file_key: None,
                    name: "alpha.txt".to_owned(),
                    kind: ItemKind::File,
                    size_bytes: 0,
                    timestamps: ItemTimestamps::zero(),
                    attributes: 0,
                    lifecycle: ItemLifecycle::Active,
                }),
                metadata_row(ItemMetadataInput {
                    item_id: ItemId::new(2),
                    volume_id,
                    file_key: FileKey::Ntfs64(43),
                    parent_file_key: None,
                    name: "beta.txt".to_owned(),
                    kind: ItemKind::File,
                    size_bytes: 0,
                    timestamps: ItemTimestamps::zero(),
                    attributes: 0,
                    lifecycle: ItemLifecycle::Active,
                }),
            ],
        );
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("vol-a"), 777, 9001);
        let entries = vec![
            UpdateLogEntry::upsert(
                UpdateSequenceNumber::new(1),
                SnapshotGeneration::new(11),
                alpha_identity,
            ),
            UpdateLogEntry::rename(
                UpdateSequenceNumber::new(2),
                SnapshotGeneration::new(12),
                beta_identity,
                Some(FileKey::Ntfs64(5)),
                "renamed.txt",
            ),
            UpdateLogEntry::tombstone(
                UpdateSequenceNumber::new(3),
                SnapshotGeneration::new(13),
                alpha_identity,
            ),
            UpdateLogEntry::checkpoint_boundary(
                UpdateSequenceNumber::new(4),
                SnapshotGeneration::new(13),
                checkpoint.clone(),
            ),
        ];

        let plan = model
            .apply_update_log_entries(&entries)
            .expect("replay applies");

        assert_eq!(
            plan,
            UpdateLogReplayPlan::Apply {
                snapshot_generation: SnapshotGeneration::new(10),
                first_sequence: UpdateSequenceNumber::new(1),
                last_sequence: UpdateSequenceNumber::new(4),
                target_generation: SnapshotGeneration::new(13),
                entry_count: 4,
            }
        );
        assert_eq!(model.generation(), SnapshotGeneration::new(13));
        assert_eq!(model.last_checkpoint(), Some(&checkpoint));
        let alpha = model
            .metadata_for_identity(alpha_identity)
            .expect("alpha metadata remains");
        assert_eq!(alpha.lifecycle(), ItemLifecycle::Tombstoned);
        let beta = model
            .metadata_for_identity(beta_identity)
            .expect("beta metadata remains");
        assert_eq!(beta.name(), "renamed.txt");
        assert_eq!(beta.parent_file_key(), Some(FileKey::Ntfs64(5)));
        assert_eq!(beta.lifecycle(), ItemLifecycle::Active);
    }

    #[test]
    fn mutable_snapshot_replay_rejects_unknown_identity_without_partial_mutation() {
        let volume_id = VolumeId::new(1);
        let known_identity = FileIdentity::new(volume_id, FileKey::Ntfs64(42));
        let unknown_identity = FileIdentity::new(volume_id, FileKey::Ntfs64(99));
        let mut model = MutableSnapshotModel::new(
            SnapshotGeneration::new(10),
            vec![ItemRecord::new(ItemId::new(1), known_identity)],
            vec![metadata_row(ItemMetadataInput {
                item_id: ItemId::new(1),
                volume_id,
                file_key: FileKey::Ntfs64(42),
                parent_file_key: None,
                name: "alpha.txt".to_owned(),
                kind: ItemKind::File,
                size_bytes: 0,
                timestamps: ItemTimestamps::zero(),
                attributes: 0,
                lifecycle: ItemLifecycle::Active,
            })],
        );
        let before = model.clone();
        let entries = vec![
            UpdateLogEntry::upsert(
                UpdateSequenceNumber::new(1),
                SnapshotGeneration::new(11),
                known_identity,
            ),
            UpdateLogEntry::tombstone(
                UpdateSequenceNumber::new(2),
                SnapshotGeneration::new(12),
                unknown_identity,
            ),
        ];

        let err = model.apply_update_log_entries(&entries).unwrap_err();

        assert_eq!(
            err,
            SnapshotReplayError::MissingItemIdentity {
                identity: unknown_identity,
            }
        );
        assert_eq!(model, before);
    }

    #[test]
    fn phase05_journal_replay_plans_dirty_on_mismatch_or_truncated_range() {
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("vol-a"), 10, 500);

        let mismatch = plan_journal_replay_from_checkpoint(
            &checkpoint,
            &CurrentJournalState::new(VolumeKey::new("vol-a"), 11, 100, 900),
        );
        assert_eq!(
            mismatch,
            JournalReplayStartDecision::Dirty(DirtyVolumeState::new(
                VolumeKey::new("vol-a"),
                DirtyVolumeReason::RebuildRequired,
                Some(checkpoint.clone()),
            ))
        );

        let truncated = plan_journal_replay_from_checkpoint(
            &checkpoint,
            &CurrentJournalState::new(VolumeKey::new("vol-a"), 10, 600, 900),
        );
        assert_eq!(
            truncated,
            JournalReplayStartDecision::Dirty(DirtyVolumeState::new(
                VolumeKey::new("vol-a"),
                DirtyVolumeReason::UntrustedCheckpoint,
                Some(checkpoint.clone()),
            ))
        );

        let ready = plan_journal_replay_from_checkpoint(
            &checkpoint,
            &CurrentJournalState::new(VolumeKey::new("vol-a"), 10, 400, 900),
        );
        assert_eq!(
            ready,
            JournalReplayStartDecision::Replay {
                from_usn: 500,
                to_usn: 900,
            }
        );
    }

    #[test]
    fn phase05_journal_replay_applies_create_delete_rename_move_metadata_and_checkpoint() {
        let volume_id = VolumeId::new(1);
        let alpha_identity = FileIdentity::new(volume_id, FileKey::Ntfs64(42));
        let beta_identity = FileIdentity::new(volume_id, FileKey::Ntfs64(43));
        let starting_checkpoint = JournalCheckpoint::new(VolumeKey::new("vol-a"), 777, 100);
        let target_checkpoint = JournalCheckpoint::new(VolumeKey::new("vol-a"), 777, 105);
        let mut model = MutableSnapshotModel::with_checkpoint(
            SnapshotGeneration::new(10),
            vec![ItemRecord::new(ItemId::new(1), alpha_identity)],
            vec![metadata_row(ItemMetadataInput {
                item_id: ItemId::new(1),
                volume_id,
                file_key: FileKey::Ntfs64(42),
                parent_file_key: Some(FileKey::Ntfs64(5)),
                name: "alpha.txt".to_owned(),
                kind: ItemKind::File,
                size_bytes: 1,
                timestamps: ItemTimestamps::zero(),
                attributes: 0x20,
                lifecycle: ItemLifecycle::Active,
            })],
            Some(starting_checkpoint.clone()),
        );

        let batch = JournalReplayBatch::new(
            starting_checkpoint,
            target_checkpoint.clone(),
            SnapshotGeneration::new(11),
            vec![
                JournalReplayRecord::create(
                    100,
                    ItemMetadata::new(ItemMetadataInput {
                        item_id: ItemId::new(2),
                        volume_id,
                        file_key: FileKey::Ntfs64(43),
                        parent_file_key: Some(FileKey::Ntfs64(5)),
                        name: "beta.txt".to_owned(),
                        kind: ItemKind::File,
                        size_bytes: 2,
                        timestamps: ItemTimestamps::new(1, 2, 3, 4),
                        attributes: 0x20,
                        lifecycle: ItemLifecycle::Active,
                    }),
                ),
                JournalReplayRecord::metadata(
                    101,
                    alpha_identity,
                    4096,
                    ItemTimestamps::new(10, 20, 30, 40),
                    0x21,
                ),
                JournalReplayRecord::rename(102, alpha_identity, "renamed.txt"),
                JournalReplayRecord::move_to(103, alpha_identity, Some(FileKey::Ntfs64(99))),
                JournalReplayRecord::delete(104, beta_identity),
            ],
        );

        let result = model
            .apply_journal_replay_batch(&batch)
            .expect("journal replay applies");

        assert_eq!(
            result,
            JournalReplayApplyResult::Applied {
                applied_records: 5,
                target_generation: SnapshotGeneration::new(11),
                checkpoint: target_checkpoint.clone(),
            }
        );
        assert_eq!(model.generation(), SnapshotGeneration::new(11));
        assert_eq!(model.last_checkpoint(), Some(&target_checkpoint));
        assert_eq!(model.item_rows().len(), 2);

        let alpha = model
            .metadata_for_identity(alpha_identity)
            .expect("alpha remains active");
        assert_eq!(alpha.name(), "renamed.txt");
        assert_eq!(alpha.parent_file_key(), Some(FileKey::Ntfs64(99)));
        assert_eq!(alpha.size_bytes(), 4096);
        assert_eq!(alpha.timestamps(), ItemTimestamps::new(10, 20, 30, 40));
        assert_eq!(alpha.attributes(), 0x21);
        assert_eq!(alpha.lifecycle(), ItemLifecycle::Dirty);

        let beta = model
            .metadata_for_identity(beta_identity)
            .expect("created beta remains addressable");
        assert_eq!(beta.lifecycle(), ItemLifecycle::Tombstoned);
    }

    #[test]
    fn phase05_journal_replay_is_idempotent_after_restart_checkpoint() {
        let volume_id = VolumeId::new(1);
        let identity = FileIdentity::new(volume_id, FileKey::Ntfs64(42));
        let starting_checkpoint = JournalCheckpoint::new(VolumeKey::new("vol-a"), 777, 100);
        let target_checkpoint = JournalCheckpoint::new(VolumeKey::new("vol-a"), 777, 101);
        let mut model = MutableSnapshotModel::with_checkpoint(
            SnapshotGeneration::new(10),
            Vec::new(),
            Vec::new(),
            Some(starting_checkpoint.clone()),
        );
        let batch = JournalReplayBatch::new(
            starting_checkpoint,
            target_checkpoint.clone(),
            SnapshotGeneration::new(11),
            vec![JournalReplayRecord::create(
                100,
                ItemMetadata::new(ItemMetadataInput {
                    item_id: ItemId::new(1),
                    volume_id,
                    file_key: FileKey::Ntfs64(42),
                    parent_file_key: None,
                    name: "created.txt".to_owned(),
                    kind: ItemKind::File,
                    size_bytes: 1,
                    timestamps: ItemTimestamps::zero(),
                    attributes: 0x20,
                    lifecycle: ItemLifecycle::Active,
                }),
            )],
        );

        let first = model
            .apply_journal_replay_batch(&batch)
            .expect("first replay applies");
        let after_first = model.clone();
        let second = model
            .apply_journal_replay_batch(&batch)
            .expect("restart replay is idempotent");

        assert!(matches!(first, JournalReplayApplyResult::Applied { .. }));
        assert_eq!(
            second,
            JournalReplayApplyResult::UpToDate {
                checkpoint: target_checkpoint,
            }
        );
        assert_eq!(model, after_first);
        assert_eq!(
            model
                .metadata_for_identity(identity)
                .expect("created item remains")
                .name(),
            "created.txt"
        );
    }

    #[test]
    fn phase05_replay_cycle_marks_dirty_without_fetching_on_journal_mismatch() {
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("vol-a"), 777, 100);
        let mut model = MutableSnapshotModel::with_checkpoint(
            SnapshotGeneration::new(10),
            Vec::new(),
            Vec::new(),
            Some(checkpoint.clone()),
        );
        let current = CurrentJournalState::new(VolumeKey::new("vol-a"), 778, 100, 200);
        let mut fetch_called = false;

        let outcome = run_journal_replay_cycle(
            &mut model,
            &checkpoint,
            &current,
            SnapshotGeneration::new(11),
            |_| {
                fetch_called = true;
                panic!("dirty replay cycle must not fetch records")
            },
        )
        .expect("dirty decision returns without fetch");

        assert_eq!(
            outcome,
            JournalReplayCycleOutcome::Dirty(DirtyVolumeState::new(
                VolumeKey::new("vol-a"),
                DirtyVolumeReason::RebuildRequired,
                Some(checkpoint),
            ))
        );
        assert!(!fetch_called);
        assert_eq!(model.generation(), SnapshotGeneration::new(10));
    }

    #[test]
    fn phase05_replay_cycle_applies_fetched_batch_and_updates_checkpoint() {
        let volume_id = VolumeId::new(1);
        let identity = FileIdentity::new(volume_id, FileKey::Ntfs64(42));
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("vol-a"), 777, 100);
        let target_checkpoint = JournalCheckpoint::new(VolumeKey::new("vol-a"), 777, 101);
        let mut model = MutableSnapshotModel::with_checkpoint(
            SnapshotGeneration::new(10),
            Vec::new(),
            Vec::new(),
            Some(checkpoint.clone()),
        );
        let current = CurrentJournalState::new(VolumeKey::new("vol-a"), 777, 100, 101);

        let outcome = run_journal_replay_cycle(
            &mut model,
            &checkpoint,
            &current,
            SnapshotGeneration::new(11),
            |request| {
                assert_eq!(request.from_usn, 100);
                assert_eq!(request.to_usn, 101);
                JournalReplayBatch::new(
                    checkpoint.clone(),
                    target_checkpoint.clone(),
                    SnapshotGeneration::new(11),
                    vec![JournalReplayRecord::create(
                        100,
                        ItemMetadata::new(ItemMetadataInput {
                            item_id: ItemId::new(1),
                            volume_id,
                            file_key: FileKey::Ntfs64(42),
                            parent_file_key: None,
                            name: "created.txt".to_owned(),
                            kind: ItemKind::File,
                            size_bytes: 1,
                            timestamps: ItemTimestamps::zero(),
                            attributes: 0x20,
                            lifecycle: ItemLifecycle::Active,
                        }),
                    )],
                )
            },
        )
        .expect("replay cycle applies");

        assert_eq!(
            outcome,
            JournalReplayCycleOutcome::Applied(JournalReplayApplyResult::Applied {
                applied_records: 1,
                target_generation: SnapshotGeneration::new(11),
                checkpoint: target_checkpoint.clone(),
            })
        );
        assert_eq!(model.last_checkpoint(), Some(&target_checkpoint));
        assert_eq!(
            model
                .metadata_for_identity(identity)
                .expect("created item exists")
                .name(),
            "created.txt"
        );
    }

    #[test]
    fn phase05_replay_cycle_reports_up_to_date_without_fetching() {
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("vol-a"), 777, 100);
        let mut model = MutableSnapshotModel::with_checkpoint(
            SnapshotGeneration::new(10),
            Vec::new(),
            Vec::new(),
            Some(checkpoint.clone()),
        );
        let current = CurrentJournalState::new(VolumeKey::new("vol-a"), 777, 50, 100);
        let mut fetch_called = false;

        let outcome = run_journal_replay_cycle(
            &mut model,
            &checkpoint,
            &current,
            SnapshotGeneration::new(11),
            |_| {
                fetch_called = true;
                panic!("up-to-date replay cycle must not fetch records")
            },
        )
        .expect("up-to-date decision returns without fetch");

        assert_eq!(
            outcome,
            JournalReplayCycleOutcome::UpToDate {
                checkpoint: checkpoint.clone(),
            }
        );
        assert!(!fetch_called);
        assert_eq!(model.last_checkpoint(), Some(&checkpoint));
    }

    #[test]
    fn recovery_completes_valid_pending_and_ignores_staged_only_generation() {
        let expected_schema = SnapshotSchemaVersion::new(1);
        let pending = manifest_with_segments(expected_schema, 6, required_segments(6));
        let current = manifest_with_segments(expected_schema, 5, required_segments(5));
        let last_known_good = manifest_with_segments(expected_schema, 4, required_segments(4));
        let staged = manifest_with_segments(expected_schema, 7, required_segments(7));

        assert_eq!(
            decide_commit_recovery(
                CommitRecoveryManifests::new(
                    Some(&staged),
                    Some(&pending),
                    Some(&current),
                    Some(&last_known_good),
                ),
                expected_schema,
            ),
            CommitRecoveryDecision::CompletePending {
                pending: SnapshotGeneration::new(6),
                previous_current: Some(SnapshotGeneration::new(5)),
            }
        );

        let corrupt_pending = manifest_with_segments(
            expected_schema,
            6,
            vec![
                segment(SnapshotSegmentKind::Items, 6, ""),
                segment(SnapshotSegmentKind::Names, 6, "names.seg"),
                segment(SnapshotSegmentKind::Volumes, 6, "volumes.seg"),
                segment(SnapshotSegmentKind::Metadata, 6, "metadata.seg"),
            ],
        );
        assert_eq!(
            decide_commit_recovery(
                CommitRecoveryManifests::new(
                    None,
                    Some(&corrupt_pending),
                    Some(&current),
                    Some(&last_known_good),
                ),
                expected_schema,
            ),
            CommitRecoveryDecision::UseCurrent(SnapshotGeneration::new(5))
        );

        assert_eq!(
            decide_commit_recovery(
                CommitRecoveryManifests::new(Some(&staged), None, None, None),
                expected_schema,
            ),
            CommitRecoveryDecision::Rebuild
        );
    }

    #[test]
    fn segment_payload_envelope_records_magic_length_checksum_and_format_identity() {
        let descriptor = SnapshotSegmentDescriptor::new(
            SnapshotSegmentKind::Items,
            SnapshotGeneration::new(9),
            SegmentFormatVersion::new(1),
        );
        let payload = b"item rows";

        let envelope = SnapshotSegmentPayloadEnvelope::from_payload(descriptor, payload);

        assert_eq!(envelope.magic(), SnapshotSegmentMagic::CURRENT);
        assert_eq!(envelope.descriptor(), descriptor);
        assert_eq!(envelope.byte_len(), payload.len() as u64);
        assert_eq!(
            envelope.checksum(),
            SegmentPayloadChecksum::from_bytes(payload)
        );
        assert_eq!(envelope.validate_payload(payload), Ok(()));
    }

    #[test]
    fn segment_payload_envelope_rejects_wrong_magic_length_or_checksum() {
        let descriptor = SnapshotSegmentDescriptor::new(
            SnapshotSegmentKind::Names,
            SnapshotGeneration::new(9),
            SegmentFormatVersion::new(1),
        );
        let payload = b"name rows";
        let checksum = SegmentPayloadChecksum::from_bytes(payload);

        let wrong_magic = SnapshotSegmentPayloadEnvelope::new(
            SnapshotSegmentMagic::new(*b"BADMAGIC"),
            descriptor,
            payload.len() as u64,
            checksum,
        );
        assert_eq!(
            wrong_magic.validate_payload(payload).unwrap_err(),
            SegmentPayloadValidationError::UnsupportedMagic {
                expected: SnapshotSegmentMagic::CURRENT,
                actual: SnapshotSegmentMagic::new(*b"BADMAGIC"),
            }
        );

        let wrong_length = SnapshotSegmentPayloadEnvelope::new(
            SnapshotSegmentMagic::CURRENT,
            descriptor,
            payload.len() as u64 + 1,
            checksum,
        );
        assert_eq!(
            wrong_length.validate_payload(payload).unwrap_err(),
            SegmentPayloadValidationError::ByteLengthMismatch {
                expected: payload.len() as u64 + 1,
                actual: payload.len() as u64,
            }
        );

        let wrong_checksum = SnapshotSegmentPayloadEnvelope::new(
            SnapshotSegmentMagic::CURRENT,
            descriptor,
            payload.len() as u64,
            SegmentPayloadChecksum::new(checksum.get() ^ 1),
        );
        assert_eq!(
            wrong_checksum.validate_payload(payload).unwrap_err(),
            SegmentPayloadValidationError::ChecksumMismatch {
                expected: SegmentPayloadChecksum::new(checksum.get() ^ 1),
                actual: checksum,
            }
        );
    }

    #[test]
    fn segment_bytes_roundtrip_descriptor_and_payload_without_filesystem_io() {
        let descriptor = SnapshotSegmentDescriptor::new(
            SnapshotSegmentKind::Metadata,
            SnapshotGeneration::new(42),
            SegmentFormatVersion::new(3),
        );
        let payload = b"metadata rows encoded by a later layer";

        let bytes = encode_snapshot_segment_bytes(descriptor, payload);
        assert_eq!(
            bytes.len(),
            SNAPSHOT_SEGMENT_BYTE_HEADER_LEN + payload.len()
        );

        let parsed = decode_snapshot_segment_bytes(&bytes).expect("encoded bytes parse");
        assert_eq!(parsed.envelope().descriptor(), descriptor);
        assert_eq!(parsed.envelope().magic(), SnapshotSegmentMagic::CURRENT);
        assert_eq!(parsed.envelope().byte_len(), payload.len() as u64);
        assert_eq!(
            parsed.envelope().checksum(),
            SegmentPayloadChecksum::from_bytes(payload)
        );
        assert_eq!(parsed.payload(), payload);
    }

    #[test]
    fn segment_byte_decoder_rejects_truncated_unknown_and_corrupt_buffers() {
        let descriptor = SnapshotSegmentDescriptor::new(
            SnapshotSegmentKind::Items,
            SnapshotGeneration::new(7),
            SegmentFormatVersion::new(1),
        );
        let payload = b"item bytes";
        let bytes = encode_snapshot_segment_bytes(descriptor, payload);

        assert_eq!(
            decode_snapshot_segment_bytes(&bytes[..SNAPSHOT_SEGMENT_BYTE_HEADER_LEN - 1])
                .unwrap_err(),
            SnapshotSegmentByteDecodeError::HeaderTooShort {
                expected: SNAPSHOT_SEGMENT_BYTE_HEADER_LEN,
                actual: SNAPSHOT_SEGMENT_BYTE_HEADER_LEN - 1,
            }
        );

        let mut unknown_kind = bytes.clone();
        unknown_kind[8] = 99;
        assert_eq!(
            decode_snapshot_segment_bytes(&unknown_kind).unwrap_err(),
            SnapshotSegmentByteDecodeError::UnknownSegmentKind(99)
        );

        let mut zero_format = bytes.clone();
        zero_format[9..11].copy_from_slice(&0_u16.to_le_bytes());
        assert_eq!(
            decode_snapshot_segment_bytes(&zero_format).unwrap_err(),
            SnapshotSegmentByteDecodeError::ZeroSegmentFormatVersion(SnapshotSegmentKind::Items)
        );

        let mut truncated_payload = bytes.clone();
        truncated_payload.pop();
        assert_eq!(
            decode_snapshot_segment_bytes(&truncated_payload).unwrap_err(),
            SnapshotSegmentByteDecodeError::InvalidPayload(
                SegmentPayloadValidationError::ByteLengthMismatch {
                    expected: payload.len() as u64,
                    actual: payload.len() as u64 - 1,
                }
            )
        );

        let mut corrupt_payload = bytes.clone();
        let last = corrupt_payload.last_mut().unwrap();
        *last ^= 0xff;
        assert_eq!(
            decode_snapshot_segment_bytes(&corrupt_payload).unwrap_err(),
            SnapshotSegmentByteDecodeError::InvalidPayload(
                SegmentPayloadValidationError::ChecksumMismatch {
                    expected: SegmentPayloadChecksum::from_bytes(payload),
                    actual: SegmentPayloadChecksum::from_bytes(
                        &corrupt_payload[SNAPSHOT_SEGMENT_BYTE_HEADER_LEN..]
                    ),
                }
            )
        );
    }

    #[test]
    fn snapshot_segment_set_assembles_and_decodes_complete_in_memory_rows() {
        let mut names = NameTable::new();
        let notes = names.intern("notes.txt");
        let users = names.intern("Users");
        let mut volumes = VolumeTable::new();
        let volume_id = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("fixture-volume"),
                r"C:",
                FileKey::Ntfs64(5),
            ))
            .unwrap();
        let metadata_rows = vec![metadata_row(ItemMetadataInput {
            item_id: ItemId::new(1),
            volume_id,
            file_key: FileKey::Ntfs64(42),
            parent_file_key: Some(FileKey::Ntfs64(5)),
            name: "notes.txt".to_owned(),
            kind: ItemKind::File,
            size_bytes: 1024,
            timestamps: ItemTimestamps::zero(),
            attributes: 0x20,
            lifecycle: ItemLifecycle::Active,
        })];
        let item_rows = vec![ItemRecord::new(
            ItemId::new(1),
            FileIdentity::new(volume_id, FileKey::Ntfs64(42)),
        )];
        let generation = SnapshotGeneration::new(12);
        let format_version = SegmentFormatVersion::new(1);

        let segment_set = encode_snapshot_segment_set(
            generation,
            format_version,
            &item_rows,
            &names,
            &volumes,
            &metadata_rows,
        )
        .expect("snapshot segment set encodes");

        assert_eq!(segment_set.generation(), generation);
        assert_eq!(segment_set.format_version(), format_version);
        assert_eq!(
            segment_set
                .segments()
                .iter()
                .map(|segment| segment.descriptor().kind())
                .collect::<Vec<_>>(),
            vec![
                SnapshotSegmentKind::Items,
                SnapshotSegmentKind::Names,
                SnapshotSegmentKind::Volumes,
                SnapshotSegmentKind::Metadata,
            ]
        );

        let items = decode_snapshot_segment_bytes(
            segment_set
                .segment(SnapshotSegmentKind::Items)
                .expect("items segment exists")
                .bytes(),
        )
        .expect("items segment envelope decodes");
        assert_eq!(
            decode_item_segment_rows(items.payload()).expect("items payload decodes"),
            item_rows
        );

        let decoded = decode_snapshot_segment_set(
            segment_set.segments().iter().map(|segment| segment.bytes()),
            generation,
            format_version,
        )
        .expect("snapshot segment set decodes");

        assert_eq!(decoded.generation(), generation);
        assert_eq!(decoded.format_version(), format_version);
        assert_eq!(decoded.names().get(notes).unwrap(), "notes.txt");
        assert_eq!(decoded.names().get(users).unwrap(), "Users");
        let decoded_volume = decoded.volumes().get(volume_id).unwrap();
        assert_eq!(decoded_volume.key().as_str(), "fixture-volume");
        assert_eq!(decoded_volume.root_path_prefix(), r"C:");
        assert_eq!(decoded_volume.root_file_key(), FileKey::Ntfs64(5));
        assert_eq!(decoded.item_rows(), item_rows.as_slice());
        assert_eq!(decoded.metadata_rows(), metadata_rows.as_slice());
    }

    #[test]
    fn snapshot_segment_set_decoder_rejects_required_kind_and_descriptor_errors() {
        let generation = SnapshotGeneration::new(7);
        let format_version = SegmentFormatVersion::new(1);
        let items = encode_test_snapshot_segment(
            SnapshotSegmentKind::Items,
            generation,
            format_version,
            &encode_item_segment_rows(&[]).expect("item rows encode"),
        );
        let names = encode_test_snapshot_segment(
            SnapshotSegmentKind::Names,
            generation,
            format_version,
            &encode_name_table_segment_rows(&NameTable::new()),
        );
        let volumes = encode_test_snapshot_segment(
            SnapshotSegmentKind::Volumes,
            generation,
            format_version,
            &encode_volume_table_segment_rows(&VolumeTable::new()),
        );
        let metadata = encode_test_snapshot_segment(
            SnapshotSegmentKind::Metadata,
            generation,
            format_version,
            &encode_metadata_segment_rows(&[]).expect("metadata rows encode"),
        );

        assert_eq!(
            decode_snapshot_segment_set(
                vec![names.as_slice(), volumes.as_slice(), metadata.as_slice()],
                generation,
                format_version,
            )
            .unwrap_err(),
            SnapshotSegmentSetDecodeError::MissingRequiredSegment(SnapshotSegmentKind::Items)
        );
        assert_eq!(
            decode_snapshot_segment_set(
                vec![
                    items.as_slice(),
                    names.as_slice(),
                    names.as_slice(),
                    volumes.as_slice(),
                    metadata.as_slice(),
                ],
                generation,
                format_version,
            )
            .unwrap_err(),
            SnapshotSegmentSetDecodeError::DuplicateSegment(SnapshotSegmentKind::Names)
        );

        let wrong_generation = encode_test_snapshot_segment(
            SnapshotSegmentKind::Names,
            SnapshotGeneration::new(8),
            format_version,
            &encode_name_table_segment_rows(&NameTable::new()),
        );
        assert_eq!(
            decode_snapshot_segment_set(
                vec![
                    items.as_slice(),
                    wrong_generation.as_slice(),
                    volumes.as_slice(),
                    metadata.as_slice(),
                ],
                generation,
                format_version,
            )
            .unwrap_err(),
            SnapshotSegmentSetDecodeError::GenerationMismatch {
                kind: SnapshotSegmentKind::Names,
                expected: generation,
                actual: SnapshotGeneration::new(8),
            }
        );

        let wrong_format = encode_test_snapshot_segment(
            SnapshotSegmentKind::Names,
            generation,
            SegmentFormatVersion::new(2),
            &encode_name_table_segment_rows(&NameTable::new()),
        );
        assert_eq!(
            decode_snapshot_segment_set(
                vec![
                    items.as_slice(),
                    wrong_format.as_slice(),
                    volumes.as_slice(),
                    metadata.as_slice(),
                ],
                generation,
                format_version,
            )
            .unwrap_err(),
            SnapshotSegmentSetDecodeError::FormatVersionMismatch {
                kind: SnapshotSegmentKind::Names,
                expected: format_version,
                actual: SegmentFormatVersion::new(2),
            }
        );
    }

    #[test]
    fn snapshot_segment_set_decoder_rejects_row_payload_errors() {
        let generation = SnapshotGeneration::new(7);
        let format_version = SegmentFormatVersion::new(1);
        let items = encode_test_snapshot_segment(
            SnapshotSegmentKind::Items,
            generation,
            format_version,
            &[1, 0, 0],
        );
        let names = encode_test_snapshot_segment(
            SnapshotSegmentKind::Names,
            generation,
            format_version,
            &encode_name_table_segment_rows(&NameTable::new()),
        );
        let volumes = encode_test_snapshot_segment(
            SnapshotSegmentKind::Volumes,
            generation,
            format_version,
            &encode_volume_table_segment_rows(&VolumeTable::new()),
        );
        let metadata = encode_test_snapshot_segment(
            SnapshotSegmentKind::Metadata,
            generation,
            format_version,
            &encode_metadata_segment_rows(&[]).expect("metadata rows encode"),
        );

        assert_eq!(
            decode_snapshot_segment_set(
                vec![
                    items.as_slice(),
                    names.as_slice(),
                    volumes.as_slice(),
                    metadata.as_slice(),
                ],
                generation,
                format_version,
            )
            .unwrap_err(),
            SnapshotSegmentSetDecodeError::ItemRows(ItemSegmentDecodeError::HeaderTooShort {
                expected: 4,
                actual: 3,
            })
        );

        let malformed_names = encode_test_snapshot_segment(
            SnapshotSegmentKind::Names,
            generation,
            format_version,
            &[1, 0, 0],
        );
        let empty_items = encode_test_snapshot_segment(
            SnapshotSegmentKind::Items,
            generation,
            format_version,
            &encode_item_segment_rows(&[]).expect("item rows encode"),
        );
        assert_eq!(
            decode_snapshot_segment_set(
                vec![
                    empty_items.as_slice(),
                    malformed_names.as_slice(),
                    volumes.as_slice(),
                    metadata.as_slice(),
                ],
                generation,
                format_version,
            )
            .unwrap_err(),
            SnapshotSegmentSetDecodeError::NameRows(NameTableSegmentDecodeError::HeaderTooShort {
                expected: 4,
                actual: 3,
            })
        );
    }

    #[test]
    fn item_segment_rows_roundtrip_in_deterministic_item_id_order() {
        let rows = vec![
            ItemRecord::new(
                ItemId::new(2),
                FileIdentity::new(
                    VolumeId::new(1),
                    FileKey::Refs128(0x1122_3344_5566_7788_99aa_bbcc_ddee_ff00),
                ),
            ),
            ItemRecord::new(
                ItemId::new(1),
                FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42)),
            ),
            ItemRecord::new(
                ItemId::new(3),
                FileIdentity::new(
                    VolumeId::new(2),
                    FileKey::FileId128([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]),
                ),
            ),
        ];

        let bytes = encode_item_segment_rows(&rows).expect("item rows encode");

        assert_eq!(bytes[0..4], 3_u32.to_le_bytes());
        assert_eq!(bytes[4..12], 1_u64.to_le_bytes());
        assert_eq!(bytes[12..16], 1_u32.to_le_bytes());
        assert_eq!(bytes[16], FILE_KEY_TAG_NTFS64);

        let decoded = decode_item_segment_rows(&bytes).expect("item rows decode");
        assert_eq!(decoded, vec![rows[1], rows[0], rows[2]]);
    }

    #[test]
    fn item_segment_rows_reject_non_dense_and_duplicate_encode_input() {
        assert_eq!(
            encode_item_segment_rows(&[
                ItemRecord::new(
                    ItemId::new(1),
                    FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42))
                ),
                ItemRecord::new(
                    ItemId::new(3),
                    FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(43))
                ),
            ])
            .unwrap_err(),
            ItemSegmentEncodeError::NonSequentialItemId {
                expected: ItemId::new(2),
                actual: ItemId::new(3),
            }
        );
        assert_eq!(
            encode_item_segment_rows(&[
                ItemRecord::new(
                    ItemId::new(1),
                    FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42))
                ),
                ItemRecord::new(
                    ItemId::new(2),
                    FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42))
                ),
            ])
            .unwrap_err(),
            ItemSegmentEncodeError::DuplicateFileIdentity {
                item_id: ItemId::new(2),
                existing: ItemId::new(1),
                identity: FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42)),
            }
        );
    }

    #[test]
    fn item_segment_rows_reject_malformed_buffers() {
        assert_eq!(
            decode_item_segment_rows(&[1, 0, 0]).unwrap_err(),
            ItemSegmentDecodeError::HeaderTooShort {
                expected: 4,
                actual: 3,
            }
        );

        let mut non_sequential =
            encode_item_segment_rows(&[single_item_record()]).expect("item rows encode");
        non_sequential[4..12].copy_from_slice(&2_u64.to_le_bytes());
        assert_eq!(
            decode_item_segment_rows(&non_sequential).unwrap_err(),
            ItemSegmentDecodeError::NonSequentialItemId {
                expected: ItemId::new(1),
                actual: ItemId::new(2),
            }
        );

        let truncated_header = vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0];
        assert_eq!(
            decode_item_segment_rows(&truncated_header).unwrap_err(),
            ItemSegmentDecodeError::RowHeaderTooShort {
                item_id: ItemId::new(1),
                expected: ITEM_SEGMENT_ROW_HEADER_LEN,
                actual: 6,
            }
        );

        let mut unknown_file_key_tag =
            encode_item_segment_rows(&[single_item_record()]).expect("item rows encode");
        unknown_file_key_tag[4 + 8 + 4] = 99;
        assert_eq!(
            decode_item_segment_rows(&unknown_file_key_tag).unwrap_err(),
            ItemSegmentDecodeError::UnknownFileKeyTag {
                item_id: ItemId::new(1),
                tag: 99,
            }
        );

        let mut truncated_file_key =
            encode_item_segment_rows(&[single_item_record()]).expect("item rows encode");
        truncated_file_key.truncate(ITEM_SEGMENT_ROW_COUNT_LEN + ITEM_SEGMENT_ROW_HEADER_LEN + 7);
        assert_eq!(
            decode_item_segment_rows(&truncated_file_key).unwrap_err(),
            ItemSegmentDecodeError::TruncatedFileKey {
                item_id: ItemId::new(1),
                tag: FILE_KEY_TAG_NTFS64,
                expected: 8,
                actual: 7,
            }
        );

        let mut duplicate_identity = encode_item_segment_rows(&[
            ItemRecord::new(
                ItemId::new(1),
                FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42)),
            ),
            ItemRecord::new(
                ItemId::new(2),
                FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(43)),
            ),
        ])
        .expect("item rows encode");
        let second_file_key_start = ITEM_SEGMENT_ROW_COUNT_LEN
            + ITEM_SEGMENT_ROW_HEADER_LEN
            + 8
            + ITEM_SEGMENT_ROW_HEADER_LEN;
        duplicate_identity[second_file_key_start..second_file_key_start + 8]
            .copy_from_slice(&42_u64.to_le_bytes());
        assert_eq!(
            decode_item_segment_rows(&duplicate_identity).unwrap_err(),
            ItemSegmentDecodeError::DuplicateFileIdentity {
                item_id: ItemId::new(2),
                existing: ItemId::new(1),
                identity: FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42)),
            }
        );

        let mut trailing =
            encode_item_segment_rows(&[single_item_record()]).expect("item rows encode");
        trailing.push(0);
        assert_eq!(
            decode_item_segment_rows(&trailing).unwrap_err(),
            ItemSegmentDecodeError::TrailingBytes {
                expected_end: trailing.len() - 1,
                actual_len: trailing.len(),
            }
        );
    }

    #[test]
    fn name_table_segment_rows_roundtrip_in_deterministic_id_order() {
        let mut names = NameTable::new();
        let notes = names.intern("notes.txt");
        let users = names.intern("Users");
        let duplicate = names.intern("notes.txt");

        let rows = encode_name_table_segment_rows(&names);

        assert_eq!(duplicate, notes);
        assert_eq!(
            rows,
            vec![
                2, 0, 0, 0, // row count
                1, 0, 0, 0, 9, 0, 0, 0, b'n', b'o', b't', b'e', b's', b'.', b't', b'x', b't', 2, 0,
                0, 0, 5, 0, 0, 0, b'U', b's', b'e', b'r', b's',
            ]
        );

        let mut decoded = decode_name_table_segment_rows(&rows).expect("name rows decode");
        assert_eq!(decoded.get(notes).unwrap(), "notes.txt");
        assert_eq!(decoded.get(users).unwrap(), "Users");
        assert_eq!(decoded.intern("notes.txt"), notes);
    }

    #[test]
    fn name_table_segment_rows_reject_malformed_buffers() {
        assert_eq!(
            decode_name_table_segment_rows(&[1, 0, 0]).unwrap_err(),
            NameTableSegmentDecodeError::HeaderTooShort {
                expected: 4,
                actual: 3,
            }
        );

        let mut non_sequential = encode_name_table_segment_rows(&{
            let mut names = NameTable::new();
            names.intern("alpha");
            names
        });
        non_sequential[4..8].copy_from_slice(&2_u32.to_le_bytes());
        assert_eq!(
            decode_name_table_segment_rows(&non_sequential).unwrap_err(),
            NameTableSegmentDecodeError::NonSequentialNameId {
                expected: NameId::new(1),
                actual: NameId::new(2),
            }
        );

        let truncated_row = vec![1, 0, 0, 0, 1, 0, 0, 0, 4, 0, 0, 0, b'a'];
        assert_eq!(
            decode_name_table_segment_rows(&truncated_row).unwrap_err(),
            NameTableSegmentDecodeError::TruncatedName {
                name_id: NameId::new(1),
                expected: 4,
                actual: 1,
            }
        );

        let invalid_utf8 = vec![1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0xff];
        assert_eq!(
            decode_name_table_segment_rows(&invalid_utf8).unwrap_err(),
            NameTableSegmentDecodeError::InvalidUtf8(NameId::new(1))
        );
    }

    #[test]
    fn volume_table_segment_rows_roundtrip_in_deterministic_id_order() {
        let mut volumes = VolumeTable::new();
        let ntfs = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("volume-ntfs"),
                r"C:",
                FileKey::Ntfs64(5),
            ))
            .unwrap();
        let refs = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("volume-refs"),
                r"R:\",
                FileKey::Refs128(0x1122_3344_5566_7788_99aa_bbcc_ddee_ff00),
            ))
            .unwrap();
        let file_id = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("volume-fileid"),
                r"F:",
                FileKey::FileId128([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16]),
            ))
            .unwrap();
        let duplicate = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("volume-ntfs"),
                r"C:",
                FileKey::Ntfs64(5),
            ))
            .unwrap();

        let rows = encode_volume_table_segment_rows(&volumes);

        assert_eq!(duplicate, ntfs);
        assert_eq!(ntfs, VolumeId::new(1));
        assert_eq!(refs, VolumeId::new(2));
        assert_eq!(file_id, VolumeId::new(3));
        assert_eq!(rows[0..4], 3_u32.to_le_bytes());

        let decoded = decode_volume_table_segment_rows(&rows).expect("volume rows decode");
        let ntfs_record = decoded.get(ntfs).unwrap();
        assert_eq!(ntfs_record.key().as_str(), "volume-ntfs");
        assert_eq!(ntfs_record.root_path_prefix(), r"C:");
        assert_eq!(ntfs_record.root_file_key(), FileKey::Ntfs64(5));
        let refs_record = decoded.get(refs).unwrap();
        assert_eq!(refs_record.key().as_str(), "volume-refs");
        assert_eq!(refs_record.root_path_prefix(), r"R:\");
        assert_eq!(
            refs_record.root_file_key(),
            FileKey::Refs128(0x1122_3344_5566_7788_99aa_bbcc_ddee_ff00)
        );
        let file_id_record = decoded.get(file_id).unwrap();
        assert_eq!(file_id_record.key().as_str(), "volume-fileid");
        assert_eq!(file_id_record.root_path_prefix(), r"F:");
        assert_eq!(
            file_id_record.root_file_key(),
            FileKey::FileId128([1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16])
        );
    }

    #[test]
    fn volume_table_segment_rows_reject_malformed_buffers() {
        assert_eq!(
            decode_volume_table_segment_rows(&[1, 0, 0]).unwrap_err(),
            VolumeTableSegmentDecodeError::HeaderTooShort {
                expected: 4,
                actual: 3,
            }
        );

        let mut non_sequential = encode_volume_table_segment_rows(&single_ntfs_volume_table());
        non_sequential[4..8].copy_from_slice(&2_u32.to_le_bytes());
        assert_eq!(
            decode_volume_table_segment_rows(&non_sequential).unwrap_err(),
            VolumeTableSegmentDecodeError::NonSequentialVolumeId {
                expected: VolumeId::new(1),
                actual: VolumeId::new(2),
            }
        );

        let truncated_row_header = vec![1, 0, 0, 0, 1, 0, 0, 0, 6];
        assert_eq!(
            decode_volume_table_segment_rows(&truncated_row_header).unwrap_err(),
            VolumeTableSegmentDecodeError::RowHeaderTooShort {
                volume_id: VolumeId::new(1),
                expected: 13,
                actual: 5,
            }
        );

        let mut truncated_volume_key =
            encode_volume_table_segment_rows(&single_ntfs_volume_table());
        truncated_volume_key.truncate(4 + 13 + 2);
        assert_eq!(
            decode_volume_table_segment_rows(&truncated_volume_key).unwrap_err(),
            VolumeTableSegmentDecodeError::TruncatedVolumeKey {
                volume_id: VolumeId::new(1),
                expected: 5,
                actual: 2,
            }
        );

        let mut invalid_volume_key_utf8 =
            encode_volume_table_segment_rows(&single_ntfs_volume_table());
        let volume_key_start = 4 + 13;
        invalid_volume_key_utf8[volume_key_start] = 0xff;
        assert_eq!(
            decode_volume_table_segment_rows(&invalid_volume_key_utf8).unwrap_err(),
            VolumeTableSegmentDecodeError::InvalidUtf8VolumeKey(VolumeId::new(1))
        );

        let mut truncated_root_prefix =
            encode_volume_table_segment_rows(&single_ntfs_volume_table());
        truncated_root_prefix.truncate(4 + 13 + "vol-a".len() + 1);
        assert_eq!(
            decode_volume_table_segment_rows(&truncated_root_prefix).unwrap_err(),
            VolumeTableSegmentDecodeError::TruncatedRootPathPrefix {
                volume_id: VolumeId::new(1),
                expected: 2,
                actual: 1,
            }
        );

        let mut invalid_root_prefix_utf8 =
            encode_volume_table_segment_rows(&single_ntfs_volume_table());
        let root_prefix_start = 4 + 13 + "vol-a".len();
        invalid_root_prefix_utf8[root_prefix_start] = 0xff;
        assert_eq!(
            decode_volume_table_segment_rows(&invalid_root_prefix_utf8).unwrap_err(),
            VolumeTableSegmentDecodeError::InvalidUtf8RootPathPrefix(VolumeId::new(1))
        );

        let mut unknown_file_key_tag =
            encode_volume_table_segment_rows(&single_ntfs_volume_table());
        unknown_file_key_tag[4 + 12] = 99;
        assert_eq!(
            decode_volume_table_segment_rows(&unknown_file_key_tag).unwrap_err(),
            VolumeTableSegmentDecodeError::UnknownFileKeyTag {
                volume_id: VolumeId::new(1),
                tag: 99,
            }
        );

        let mut truncated_file_key = encode_volume_table_segment_rows(&single_ntfs_volume_table());
        truncated_file_key.pop();
        assert_eq!(
            decode_volume_table_segment_rows(&truncated_file_key).unwrap_err(),
            VolumeTableSegmentDecodeError::TruncatedFileKey {
                volume_id: VolumeId::new(1),
                tag: 1,
                expected: 8,
                actual: 7,
            }
        );

        let mut duplicate_key = encode_volume_table_segment_rows(&{
            let mut volumes = VolumeTable::new();
            volumes
                .intern(VolumeRecord::new(
                    VolumeKey::new("vol-a"),
                    r"C:",
                    FileKey::Ntfs64(5),
                ))
                .unwrap();
            volumes
                .intern(VolumeRecord::new(
                    VolumeKey::new("vol-b"),
                    r"D:",
                    FileKey::Ntfs64(6),
                ))
                .unwrap();
            volumes
        });
        let second_key_start = 4 + 13 + "vol-a".len() + "C:".len() + 8 + 13;
        duplicate_key[second_key_start..second_key_start + "vol-a".len()].copy_from_slice(b"vol-a");
        assert_eq!(
            decode_volume_table_segment_rows(&duplicate_key).unwrap_err(),
            VolumeTableSegmentDecodeError::DuplicateVolumeKey {
                volume_id: VolumeId::new(2),
                existing: VolumeId::new(1),
            }
        );

        let mut trailing = encode_volume_table_segment_rows(&single_ntfs_volume_table());
        trailing.push(0);
        assert_eq!(
            decode_volume_table_segment_rows(&trailing).unwrap_err(),
            VolumeTableSegmentDecodeError::TrailingBytes {
                expected_end: trailing.len() - 1,
                actual_len: trailing.len(),
            }
        );
    }

    #[test]
    fn metadata_segment_rows_roundtrip_in_deterministic_item_id_order() {
        let rows = vec![
            metadata_row(ItemMetadataInput {
                item_id: ItemId::new(2),
                volume_id: VolumeId::new(1),
                file_key: FileKey::Refs128(0x1122_3344_5566_7788_99aa_bbcc_ddee_ff00),
                parent_file_key: Some(FileKey::FileId128([
                    16, 15, 14, 13, 12, 11, 10, 9, 8, 7, 6, 5, 4, 3, 2, 1,
                ])),
                name: "beta.bin".to_owned(),
                kind: ItemKind::Directory,
                size_bytes: 2048,
                timestamps: ItemTimestamps::new(201, 202, 203, 204),
                attributes: 0x10,
                lifecycle: ItemLifecycle::Tombstoned,
            }),
            metadata_row(ItemMetadataInput {
                item_id: ItemId::new(1),
                volume_id: VolumeId::new(1),
                file_key: FileKey::Ntfs64(42),
                parent_file_key: Some(FileKey::Ntfs64(5)),
                name: "alpha.txt".to_owned(),
                kind: ItemKind::File,
                size_bytes: 1024,
                timestamps: ItemTimestamps::new(101, 102, 103, 104),
                attributes: 0x20,
                lifecycle: ItemLifecycle::Active,
            }),
            metadata_row(ItemMetadataInput {
                item_id: ItemId::new(3),
                volume_id: VolumeId::new(2),
                file_key: FileKey::FileId128([
                    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16,
                ]),
                parent_file_key: None,
                name: "gamma".to_owned(),
                kind: ItemKind::Other,
                size_bytes: 0,
                timestamps: ItemTimestamps::new(301, 302, 303, 304),
                attributes: 0x400,
                lifecycle: ItemLifecycle::Dirty,
            }),
        ];

        let bytes = encode_metadata_segment_rows(&rows).expect("metadata rows encode");

        assert_eq!(bytes[0..4], 3_u32.to_le_bytes());
        assert_eq!(bytes[4..12], 1_u64.to_le_bytes());

        let decoded = decode_metadata_segment_rows(&bytes).expect("metadata rows decode");
        assert_eq!(
            decoded,
            vec![rows[1].clone(), rows[0].clone(), rows[2].clone()]
        );
    }

    #[test]
    fn metadata_segment_rows_reject_malformed_buffers() {
        assert_eq!(
            decode_metadata_segment_rows(&[1, 0, 0]).unwrap_err(),
            MetadataSegmentDecodeError::HeaderTooShort {
                expected: 4,
                actual: 3,
            }
        );

        let mut non_sequential =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        non_sequential[4..12].copy_from_slice(&2_u64.to_le_bytes());
        assert_eq!(
            decode_metadata_segment_rows(&non_sequential).unwrap_err(),
            MetadataSegmentDecodeError::NonSequentialItemId {
                expected: ItemId::new(1),
                actual: ItemId::new(2),
            }
        );

        let truncated_header = vec![1, 0, 0, 0, 1, 0, 0, 0, 0, 0];
        assert_eq!(
            decode_metadata_segment_rows(&truncated_header).unwrap_err(),
            MetadataSegmentDecodeError::RowHeaderTooShort {
                item_id: ItemId::new(1),
                expected: METADATA_SEGMENT_ROW_HEADER_LEN,
                actual: 6,
            }
        );

        let mut unknown_file_key_tag =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        unknown_file_key_tag[4 + 16] = 99;
        assert_eq!(
            decode_metadata_segment_rows(&unknown_file_key_tag).unwrap_err(),
            MetadataSegmentDecodeError::UnknownFileKeyTag {
                item_id: ItemId::new(1),
                tag: 99,
            }
        );

        let mut invalid_parent_presence =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        invalid_parent_presence[4 + 17] = 2;
        assert_eq!(
            decode_metadata_segment_rows(&invalid_parent_presence).unwrap_err(),
            MetadataSegmentDecodeError::InvalidParentPresenceTag {
                item_id: ItemId::new(1),
                tag: 2,
            }
        );

        let mut parent_tag_without_presence =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        parent_tag_without_presence[4 + 18] = FILE_KEY_TAG_NTFS64;
        assert_eq!(
            decode_metadata_segment_rows(&parent_tag_without_presence).unwrap_err(),
            MetadataSegmentDecodeError::ParentTagWithoutPresence {
                item_id: ItemId::new(1),
                tag: FILE_KEY_TAG_NTFS64,
            }
        );

        let mut missing_parent_tag =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        missing_parent_tag[4 + 17] = 1;
        assert_eq!(
            decode_metadata_segment_rows(&missing_parent_tag).unwrap_err(),
            MetadataSegmentDecodeError::MissingParentFileKeyTag(ItemId::new(1))
        );

        let mut unknown_parent_tag =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        unknown_parent_tag[4 + 17] = 1;
        unknown_parent_tag[4 + 18] = 99;
        assert_eq!(
            decode_metadata_segment_rows(&unknown_parent_tag).unwrap_err(),
            MetadataSegmentDecodeError::UnknownParentFileKeyTag {
                item_id: ItemId::new(1),
                tag: 99,
            }
        );

        let mut invalid_kind =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        invalid_kind[4 + 19] = 99;
        assert_eq!(
            decode_metadata_segment_rows(&invalid_kind).unwrap_err(),
            MetadataSegmentDecodeError::InvalidItemKindTag {
                item_id: ItemId::new(1),
                tag: 99,
            }
        );

        let mut invalid_lifecycle =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        invalid_lifecycle[4 + 20] = 99;
        assert_eq!(
            decode_metadata_segment_rows(&invalid_lifecycle).unwrap_err(),
            MetadataSegmentDecodeError::InvalidItemLifecycleTag {
                item_id: ItemId::new(1),
                tag: 99,
            }
        );

        let mut truncated_file_key =
            encode_metadata_segment_rows(&[metadata_row(ItemMetadataInput {
                item_id: ItemId::new(1),
                volume_id: VolumeId::new(1),
                file_key: FileKey::Ntfs64(42),
                parent_file_key: None,
                name: String::new(),
                kind: ItemKind::File,
                size_bytes: 0,
                timestamps: ItemTimestamps::zero(),
                attributes: 0,
                lifecycle: ItemLifecycle::Active,
            })])
            .expect("metadata rows encode");
        truncated_file_key
            .truncate(METADATA_SEGMENT_ROW_COUNT_LEN + METADATA_SEGMENT_ROW_HEADER_LEN + 7);
        assert_eq!(
            decode_metadata_segment_rows(&truncated_file_key).unwrap_err(),
            MetadataSegmentDecodeError::TruncatedFileKey {
                item_id: ItemId::new(1),
                tag: FILE_KEY_TAG_NTFS64,
                expected: 8,
                actual: 7,
            }
        );

        let mut truncated_parent_file_key =
            encode_metadata_segment_rows(&[metadata_row(ItemMetadataInput {
                item_id: ItemId::new(1),
                volume_id: VolumeId::new(1),
                file_key: FileKey::Ntfs64(42),
                parent_file_key: Some(FileKey::Ntfs64(5)),
                name: String::new(),
                kind: ItemKind::File,
                size_bytes: 0,
                timestamps: ItemTimestamps::zero(),
                attributes: 0,
                lifecycle: ItemLifecycle::Active,
            })])
            .expect("metadata rows encode");
        truncated_parent_file_key
            .truncate(METADATA_SEGMENT_ROW_COUNT_LEN + METADATA_SEGMENT_ROW_HEADER_LEN + 8 + 7);
        assert_eq!(
            decode_metadata_segment_rows(&truncated_parent_file_key).unwrap_err(),
            MetadataSegmentDecodeError::TruncatedParentFileKey {
                item_id: ItemId::new(1),
                tag: FILE_KEY_TAG_NTFS64,
                expected: 8,
                actual: 7,
            }
        );

        let mut truncated_name =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        truncated_name
            .truncate(METADATA_SEGMENT_ROW_COUNT_LEN + METADATA_SEGMENT_ROW_HEADER_LEN + 8 + 2);
        assert_eq!(
            decode_metadata_segment_rows(&truncated_name).unwrap_err(),
            MetadataSegmentDecodeError::TruncatedName {
                item_id: ItemId::new(1),
                expected: 9,
                actual: 2,
            }
        );

        let mut invalid_utf8 =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        let name_start = METADATA_SEGMENT_ROW_COUNT_LEN + METADATA_SEGMENT_ROW_HEADER_LEN + 8;
        invalid_utf8[name_start] = 0xff;
        assert_eq!(
            decode_metadata_segment_rows(&invalid_utf8).unwrap_err(),
            MetadataSegmentDecodeError::InvalidUtf8Name(ItemId::new(1))
        );

        let mut trailing =
            encode_metadata_segment_rows(&[single_metadata_row()]).expect("metadata rows encode");
        trailing.push(0);
        assert_eq!(
            decode_metadata_segment_rows(&trailing).unwrap_err(),
            MetadataSegmentDecodeError::TrailingBytes {
                expected_end: trailing.len() - 1,
                actual_len: trailing.len(),
            }
        );
    }

    #[test]
    fn manifest_exposes_segments_in_deterministic_serialization_order() {
        let manifest = manifest_with_segments(
            SnapshotSchemaVersion::new(1),
            9,
            vec![
                segment(SnapshotSegmentKind::Metadata, 9, "metadata.seg"),
                segment(SnapshotSegmentKind::Items, 9, "items.seg"),
                segment(SnapshotSegmentKind::Volumes, 9, "volumes.seg"),
                segment(SnapshotSegmentKind::Names, 9, "names.seg"),
            ],
        );

        let ordered_kinds = manifest
            .segments_in_deterministic_order()
            .into_iter()
            .map(|segment| segment.descriptor().kind())
            .collect::<Vec<_>>();

        assert_eq!(
            ordered_kinds,
            vec![
                SnapshotSegmentKind::Items,
                SnapshotSegmentKind::Names,
                SnapshotSegmentKind::Volumes,
                SnapshotSegmentKind::Metadata,
            ]
        );
        assert_eq!(
            manifest.segments()[0].descriptor().kind(),
            SnapshotSegmentKind::Metadata
        );
    }

    #[test]
    fn version_compatibility_is_decided_without_loading_bytes() {
        assert_eq!(
            decide_snapshot_schema_compatibility(
                SnapshotSchemaVersion::new(1),
                SnapshotSchemaVersion::new(1),
            ),
            SnapshotSchemaCompatibility::Current
        );
        assert_eq!(
            decide_snapshot_schema_compatibility(
                SnapshotSchemaVersion::new(0),
                SnapshotSchemaVersion::new(1),
            ),
            SnapshotSchemaCompatibility::InvalidZero
        );
        assert_eq!(
            decide_snapshot_schema_compatibility(
                SnapshotSchemaVersion::new(2),
                SnapshotSchemaVersion::new(1),
            ),
            SnapshotSchemaCompatibility::UnsupportedFuture {
                observed: SnapshotSchemaVersion::new(2),
                current: SnapshotSchemaVersion::new(1),
            }
        );
        assert_eq!(
            decide_snapshot_schema_compatibility(
                SnapshotSchemaVersion::new(1),
                SnapshotSchemaVersion::new(2),
            ),
            SnapshotSchemaCompatibility::RequiresMigration {
                observed: SnapshotSchemaVersion::new(1),
                current: SnapshotSchemaVersion::new(2),
            }
        );

        assert_eq!(
            decide_segment_format_compatibility(
                SegmentFormatVersion::new(1),
                SegmentFormatVersion::new(2),
            ),
            SegmentFormatCompatibility::Readable
        );
        assert_eq!(
            decide_segment_format_compatibility(
                SegmentFormatVersion::new(0),
                SegmentFormatVersion::new(2),
            ),
            SegmentFormatCompatibility::InvalidZero
        );
        assert_eq!(
            decide_segment_format_compatibility(
                SegmentFormatVersion::new(3),
                SegmentFormatVersion::new(2),
            ),
            SegmentFormatCompatibility::UnsupportedFuture {
                observed: SegmentFormatVersion::new(3),
                current: SegmentFormatVersion::new(2),
            }
        );
    }

    #[test]
    fn snapshot_schema_migration_plan_uses_current_schema_without_steps() {
        assert_eq!(
            plan_snapshot_schema_migration(
                SnapshotSchemaVersion::new(3),
                SnapshotSchemaVersion::new(3),
                &[],
            ),
            SnapshotSchemaMigrationPlan::UseAsIs {
                schema_version: SnapshotSchemaVersion::new(3),
            }
        );
    }

    #[test]
    fn snapshot_schema_migration_plan_requires_contiguous_owned_steps() {
        let migrations = [
            SnapshotSchemaMigrationStep::new(
                SnapshotSchemaVersion::new(1),
                SnapshotSchemaVersion::new(2),
            ),
            SnapshotSchemaMigrationStep::new(
                SnapshotSchemaVersion::new(2),
                SnapshotSchemaVersion::new(3),
            ),
        ];

        assert_eq!(
            plan_snapshot_schema_migration(
                SnapshotSchemaVersion::new(1),
                SnapshotSchemaVersion::new(3),
                &migrations,
            ),
            SnapshotSchemaMigrationPlan::Apply {
                observed: SnapshotSchemaVersion::new(1),
                current: SnapshotSchemaVersion::new(3),
                steps: migrations.to_vec(),
            }
        );
    }

    #[test]
    fn snapshot_schema_migration_plan_rebuilds_when_steps_are_missing_or_schema_is_unsafe() {
        assert_eq!(
            plan_snapshot_schema_migration(
                SnapshotSchemaVersion::new(1),
                SnapshotSchemaVersion::new(3),
                &[SnapshotSchemaMigrationStep::new(
                    SnapshotSchemaVersion::new(1),
                    SnapshotSchemaVersion::new(2),
                )],
            ),
            SnapshotSchemaMigrationPlan::Rebuild {
                reason: SnapshotSchemaMigrationRebuildReason::MissingMigrationStep {
                    from: SnapshotSchemaVersion::new(2),
                    current: SnapshotSchemaVersion::new(3),
                },
            }
        );
        assert_eq!(
            plan_snapshot_schema_migration(
                SnapshotSchemaVersion::new(4),
                SnapshotSchemaVersion::new(3),
                &[],
            ),
            SnapshotSchemaMigrationPlan::Rebuild {
                reason: SnapshotSchemaMigrationRebuildReason::UnsupportedFuture {
                    observed: SnapshotSchemaVersion::new(4),
                    current: SnapshotSchemaVersion::new(3),
                },
            }
        );
        assert_eq!(
            plan_snapshot_schema_migration(
                SnapshotSchemaVersion::new(0),
                SnapshotSchemaVersion::new(3),
                &[],
            ),
            SnapshotSchemaMigrationPlan::Rebuild {
                reason: SnapshotSchemaMigrationRebuildReason::InvalidZero,
            }
        );
    }

    #[test]
    fn name_table_interns_duplicate_names_with_deterministic_ids() {
        let mut names = NameTable::new();

        let first_notes = names.intern("notes.txt");
        let users = names.intern("Users");
        let second_notes = names.intern("notes.txt");

        assert_eq!(first_notes, NameId::new(1));
        assert_eq!(users, NameId::new(2));
        assert_eq!(second_notes, first_notes);
        assert_eq!(names.get(first_notes).unwrap(), "notes.txt");
        assert_eq!(
            names.get(NameId::new(99)).unwrap_err(),
            NameTableError::MissingName(NameId::new(99))
        );
    }

    #[test]
    fn volume_table_interns_duplicate_volume_keys_with_deterministic_ids() {
        let mut volumes = VolumeTable::new();

        let first = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("fixture-volume-a"),
                "V:",
                FileKey::Ntfs64(5),
            ))
            .unwrap();
        let duplicate = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("fixture-volume-a"),
                "V:",
                FileKey::Ntfs64(5),
            ))
            .unwrap();
        let second = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("fixture-volume-b"),
                "W:",
                FileKey::Ntfs64(9),
            ))
            .unwrap();

        assert_eq!(first, VolumeId::new(1));
        assert_eq!(duplicate, first);
        assert_eq!(second, VolumeId::new(2));

        let record = volumes.get(first).unwrap();
        assert_eq!(record.key().as_str(), "fixture-volume-a");
        assert_eq!(record.root_path_prefix(), "V:");
        assert_eq!(record.root_file_key(), FileKey::Ntfs64(5));
        assert_eq!(
            volumes.get(VolumeId::new(99)).unwrap_err(),
            VolumeTableError::MissingVolume(VolumeId::new(99))
        );
    }

    #[test]
    fn parent_graph_reconstructs_paths_by_item_id_and_file_identity() {
        let mut volumes = VolumeTable::new();
        let volume_id = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("fixture-volume"),
                "V:",
                FileKey::Ntfs64(5),
            ))
            .unwrap();
        let mut graph = ParentGraph::new();
        graph.insert_metadata(metadata(
            ItemId::new(10),
            volume_id,
            FileKey::Ntfs64(10),
            Some(FileKey::Ntfs64(5)),
            "Users",
        ));
        graph.insert_metadata(metadata(
            ItemId::new(11),
            volume_id,
            FileKey::Ntfs64(11),
            Some(FileKey::Ntfs64(10)),
            "alice",
        ));
        graph.insert_metadata(metadata(
            ItemId::new(12),
            volume_id,
            FileKey::Ntfs64(12),
            Some(FileKey::Ntfs64(11)),
            "notes.txt",
        ));

        assert_eq!(
            graph
                .reconstruct_path_by_item_id(&volumes, ItemId::new(12))
                .unwrap(),
            r"V:\Users\alice\notes.txt"
        );
        assert_eq!(
            graph
                .reconstruct_path_by_identity(
                    &volumes,
                    FileIdentity::new(volume_id, FileKey::Ntfs64(12))
                )
                .unwrap(),
            r"V:\Users\alice\notes.txt"
        );
        assert_eq!(
            graph
                .reconstruct_path_by_identity(
                    &volumes,
                    FileIdentity::new(volume_id, FileKey::Ntfs64(5))
                )
                .unwrap(),
            r"V:\"
        );
    }

    #[test]
    fn parent_graph_reports_missing_parent_without_panicking() {
        let mut volumes = VolumeTable::new();
        let volume_id = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("fixture-volume"),
                "V:",
                FileKey::Ntfs64(5),
            ))
            .unwrap();
        let mut graph = ParentGraph::new();
        graph.insert_metadata(metadata(
            ItemId::new(12),
            volume_id,
            FileKey::Ntfs64(12),
            Some(FileKey::Ntfs64(11)),
            "notes.txt",
        ));

        assert_eq!(
            graph
                .reconstruct_path_by_item_id(&volumes, ItemId::new(12))
                .unwrap_err(),
            PathModelError::MissingParent {
                child: FileIdentity::new(volume_id, FileKey::Ntfs64(12)),
                parent: Some(FileIdentity::new(volume_id, FileKey::Ntfs64(11))),
            }
        );
    }

    #[test]
    fn parent_graph_reports_parent_cycle_without_panicking() {
        let mut volumes = VolumeTable::new();
        let volume_id = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("fixture-volume"),
                "V:",
                FileKey::Ntfs64(5),
            ))
            .unwrap();
        let mut graph = ParentGraph::new();
        graph.insert_metadata(metadata(
            ItemId::new(10),
            volume_id,
            FileKey::Ntfs64(10),
            Some(FileKey::Ntfs64(11)),
            "loop-a",
        ));
        graph.insert_metadata(metadata(
            ItemId::new(11),
            volume_id,
            FileKey::Ntfs64(11),
            Some(FileKey::Ntfs64(10)),
            "loop-b",
        ));

        assert_eq!(
            graph
                .reconstruct_path_by_item_id(&volumes, ItemId::new(10))
                .unwrap_err(),
            PathModelError::Cycle(FileIdentity::new(volume_id, FileKey::Ntfs64(10)))
        );
    }

    #[test]
    fn parent_graph_reports_missing_name_without_panicking() {
        let mut volumes = VolumeTable::new();
        let volume_id = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("fixture-volume"),
                "V:",
                FileKey::Ntfs64(5),
            ))
            .unwrap();
        let mut graph = ParentGraph::new();
        graph.insert_metadata(metadata(
            ItemId::new(10),
            volume_id,
            FileKey::Ntfs64(10),
            Some(FileKey::Ntfs64(5)),
            "",
        ));

        assert_eq!(
            graph
                .reconstruct_path_by_item_id(&volumes, ItemId::new(10))
                .unwrap_err(),
            PathModelError::MissingName(FileIdentity::new(volume_id, FileKey::Ntfs64(10)))
        );
    }

    fn metadata(
        item_id: ItemId,
        volume_id: VolumeId,
        file_key: FileKey,
        parent_file_key: Option<FileKey>,
        name: &str,
    ) -> ItemMetadata {
        ItemMetadata::new(ItemMetadataInput {
            item_id,
            volume_id,
            file_key,
            parent_file_key,
            name: name.to_owned(),
            kind: ItemKind::File,
            size_bytes: 0,
            timestamps: ItemTimestamps::zero(),
            attributes: 0,
            lifecycle: ItemLifecycle::Active,
        })
    }

    fn manifest_with_segments(
        schema_version: SnapshotSchemaVersion,
        generation: u64,
        segments: Vec<SnapshotManifestSegment>,
    ) -> SnapshotManifest {
        SnapshotManifest::with_segments(
            schema_version,
            SnapshotGeneration::new(generation),
            segments,
            Vec::new(),
        )
    }

    fn required_segments(generation: u64) -> Vec<SnapshotManifestSegment> {
        vec![
            segment(SnapshotSegmentKind::Items, generation, "items.seg"),
            segment(SnapshotSegmentKind::Names, generation, "names.seg"),
            segment(SnapshotSegmentKind::Volumes, generation, "volumes.seg"),
            segment(SnapshotSegmentKind::Metadata, generation, "metadata.seg"),
        ]
    }

    fn segment(
        kind: SnapshotSegmentKind,
        generation: u64,
        logical_name: &str,
    ) -> SnapshotManifestSegment {
        SnapshotManifestSegment::new(
            SnapshotSegmentDescriptor::new(
                kind,
                SnapshotGeneration::new(generation),
                SegmentFormatVersion::new(1),
            ),
            logical_name,
        )
    }

    fn single_ntfs_volume_table() -> VolumeTable {
        let mut volumes = VolumeTable::new();
        volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("vol-a"),
                r"C:",
                FileKey::Ntfs64(5),
            ))
            .unwrap();
        volumes
    }

    fn metadata_row(input: ItemMetadataInput) -> ItemMetadata {
        ItemMetadata::new(input)
    }

    fn single_metadata_row() -> ItemMetadata {
        metadata_row(ItemMetadataInput {
            item_id: ItemId::new(1),
            volume_id: VolumeId::new(1),
            file_key: FileKey::Ntfs64(42),
            parent_file_key: None,
            name: "alpha.txt".to_owned(),
            kind: ItemKind::File,
            size_bytes: 1024,
            timestamps: ItemTimestamps::zero(),
            attributes: 0x20,
            lifecycle: ItemLifecycle::Active,
        })
    }

    fn single_item_record() -> ItemRecord {
        ItemRecord::new(
            ItemId::new(1),
            FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42)),
        )
    }

    fn encode_test_snapshot_segment(
        kind: SnapshotSegmentKind,
        generation: SnapshotGeneration,
        format_version: SegmentFormatVersion,
        payload: &[u8],
    ) -> Vec<u8> {
        encode_snapshot_segment_bytes(
            SnapshotSegmentDescriptor::new(kind, generation, format_version),
            payload,
        )
    }
}
