//! Foundational model types shared by FFinder crates.
//!
//! This crate intentionally contains no Windows API calls. Platform-specific
//! crates convert raw filesystem records into these project-owned types.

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
    pub const fn attributes(&self) -> u32 {
        self.attributes
    }

    #[must_use]
    pub const fn lifecycle(&self) -> ItemLifecycle {
        self.lifecycle
    }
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

/// In-memory manifest identity for a future durable snapshot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotManifest {
    schema_version: SnapshotSchemaVersion,
    generation: SnapshotGeneration,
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
    pub fn journal_checkpoints(&self) -> &[JournalCheckpoint] {
        &self.journal_checkpoints
    }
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
}
