use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ffinder_core_model::{
    SnapshotGeneration, SnapshotManifest, SnapshotManifestSegmentValidationError,
    SnapshotSchemaVersion, SnapshotSegmentKind, decode_snapshot_segment_bytes,
    validate_snapshot_manifest_segments,
};

static NEXT_STAGING_ID: AtomicU64 = AtomicU64::new(1);

/// Filesystem-backed snapshot generation publisher.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SnapshotStore {
    root: PathBuf,
}

impl SnapshotStore {
    #[must_use]
    pub fn new(root: impl AsRef<Path>) -> Self {
        Self {
            root: root.as_ref().to_path_buf(),
        }
    }

    #[must_use]
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn publish_snapshot_generation<'a, I>(
        &self,
        manifest: &SnapshotManifest,
        expected_schema: SnapshotSchemaVersion,
        segments: I,
    ) -> Result<PublishedSnapshotGeneration, SnapshotStoreError>
    where
        I: IntoIterator<Item = &'a [u8]>,
    {
        let segments = segments.into_iter().collect::<Vec<_>>();
        validate_snapshot_manifest_segments(manifest, expected_schema, segments.iter().copied())
            .map_err(SnapshotStoreError::ManifestSegments)?;

        for segment in manifest.segments() {
            validate_logical_name(segment.descriptor().kind(), segment.logical_name())?;
        }

        let snapshots_dir = self.root.join("snapshots");
        let final_dir = snapshots_dir.join(generation_dir_name(manifest.generation()));
        if final_dir.exists() {
            return Err(SnapshotStoreError::GenerationAlreadyExists {
                generation: manifest.generation(),
                path: final_dir,
            });
        }

        fs::create_dir_all(&snapshots_dir).map_err(|error| SnapshotStoreError::Io {
            operation: SnapshotStoreIoOperation::CreateSnapshotsDirectory,
            kind: error.kind(),
        })?;

        let staging_dir = self.create_staging_dir(&snapshots_dir, manifest.generation())?;
        let result = self.write_and_publish(manifest, &segments, &staging_dir, &final_dir);
        if result.is_err() {
            let _ = fs::remove_dir_all(&staging_dir);
        }
        result
    }

    pub fn publish_current_generation_pointer(
        &self,
        generation: SnapshotGeneration,
    ) -> Result<(), SnapshotStoreError> {
        self.publish_current_generation_pointer_with_replacer(
            generation,
            rename_current_generation_pointer,
        )
    }

    pub fn publish_last_known_good_generation_pointer(
        &self,
        generation: SnapshotGeneration,
    ) -> Result<(), SnapshotStoreError> {
        self.publish_generation_pointer_with_replacer(
            generation,
            GenerationPointerKind::LastKnownGood,
            rename_last_known_good_generation_pointer,
        )
    }

    fn publish_current_generation_pointer_with_replacer<F>(
        &self,
        generation: SnapshotGeneration,
        replace_pointer: F,
    ) -> Result<(), SnapshotStoreError>
    where
        F: FnOnce(&Path, &Path) -> Result<(), SnapshotStoreError>,
    {
        self.publish_generation_pointer_with_replacer(
            generation,
            GenerationPointerKind::Current,
            replace_pointer,
        )
    }

    fn publish_generation_pointer_with_replacer<F>(
        &self,
        generation: SnapshotGeneration,
        pointer_kind: GenerationPointerKind,
        replace_pointer: F,
    ) -> Result<(), SnapshotStoreError>
    where
        F: FnOnce(&Path, &Path) -> Result<(), SnapshotStoreError>,
    {
        let snapshots_dir = self.root.join("snapshots");
        let generation_dir = snapshots_dir.join(generation_dir_name(generation));
        if !generation_dir.is_dir() {
            return Err(SnapshotStoreError::GenerationDirectoryMissing {
                generation,
                path: generation_dir,
            });
        }

        fs::create_dir_all(&snapshots_dir).map_err(|error| SnapshotStoreError::Io {
            operation: SnapshotStoreIoOperation::CreateSnapshotsDirectory,
            kind: error.kind(),
        })?;

        let pointer_path = pointer_kind.path(&snapshots_dir);
        let temp_path = self.generation_pointer_temp_path(&snapshots_dir, generation, pointer_kind);
        let result =
            write_generation_pointer(&temp_path, generation, pointer_kind.write_operation())
                .and_then(|()| replace_pointer(&temp_path, &pointer_path));
        if result.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        result
    }

    pub fn read_current_generation_pointer(
        &self,
    ) -> Result<SnapshotGeneration, SnapshotStoreError> {
        self.read_generation_pointer(GenerationPointerKind::Current)
    }

    pub fn read_last_known_good_generation_pointer(
        &self,
    ) -> Result<SnapshotGeneration, SnapshotStoreError> {
        self.read_generation_pointer(GenerationPointerKind::LastKnownGood)
    }

    fn read_generation_pointer(
        &self,
        pointer_kind: GenerationPointerKind,
    ) -> Result<SnapshotGeneration, SnapshotStoreError> {
        let path = pointer_kind.path(&self.root.join("snapshots"));
        let contents = fs::read_to_string(&path).map_err(|error| SnapshotStoreError::Io {
            operation: pointer_kind.read_operation(),
            kind: error.kind(),
        })?;
        parse_generation_pointer(&contents).map_err(|error| pointer_kind.parse_error(error))
    }

    pub fn load_current_snapshot_segments(
        &self,
        manifest: &SnapshotManifest,
        expected_schema: SnapshotSchemaVersion,
    ) -> Result<LoadedSnapshotSegments, SnapshotStoreError> {
        self.load_snapshot_segments(manifest, expected_schema, GenerationPointerKind::Current)
    }

    pub fn load_last_known_good_snapshot_segments(
        &self,
        manifest: &SnapshotManifest,
        expected_schema: SnapshotSchemaVersion,
    ) -> Result<LoadedSnapshotSegments, SnapshotStoreError> {
        self.load_snapshot_segments(
            manifest,
            expected_schema,
            GenerationPointerKind::LastKnownGood,
        )
    }

    fn load_snapshot_segments(
        &self,
        manifest: &SnapshotManifest,
        expected_schema: SnapshotSchemaVersion,
        pointer_kind: GenerationPointerKind,
    ) -> Result<LoadedSnapshotSegments, SnapshotStoreError> {
        let pointer_generation = self.read_generation_pointer(pointer_kind)?;
        if pointer_generation != manifest.generation() {
            return Err(
                pointer_kind.generation_mismatch_error(manifest.generation(), pointer_generation)
            );
        }

        for segment in manifest.segments() {
            validate_logical_name(segment.descriptor().kind(), segment.logical_name())?;
        }

        let generation_path = self
            .root
            .join("snapshots")
            .join(generation_dir_name(pointer_generation));
        if !generation_path.is_dir() {
            return Err(SnapshotStoreError::GenerationDirectoryMissing {
                generation: pointer_generation,
                path: generation_path,
            });
        }

        let mut loaded_segments = Vec::new();
        for segment in manifest.segments_in_deterministic_order() {
            let kind = segment.descriptor().kind();
            let logical_name = segment.logical_name();
            let path = generation_path.join(logical_name);
            let bytes = fs::read(&path).map_err(|error| SnapshotStoreError::SegmentFileRead {
                kind,
                logical_name: logical_name.to_string(),
                path: path.clone(),
                io_kind: error.kind(),
            })?;
            loaded_segments.push(LoadedSnapshotSegment {
                kind,
                logical_name: logical_name.to_string(),
                path,
                bytes,
            });
        }

        validate_snapshot_manifest_segments(
            manifest,
            expected_schema,
            loaded_segments
                .iter()
                .map(|segment| segment.bytes.as_slice()),
        )
        .map_err(SnapshotStoreError::ManifestSegments)?;

        Ok(LoadedSnapshotSegments {
            generation: pointer_generation,
            generation_path,
            segments: loaded_segments,
        })
    }

    fn create_staging_dir(
        &self,
        snapshots_dir: &Path,
        generation: SnapshotGeneration,
    ) -> Result<PathBuf, SnapshotStoreError> {
        for _ in 0..16 {
            let id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
            let staging_dir = snapshots_dir.join(format!(
                ".staging-generation-{}-{}-{id}",
                generation.get(),
                std::process::id()
            ));
            match fs::create_dir(&staging_dir) {
                Ok(()) => return Ok(staging_dir),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(SnapshotStoreError::Io {
                        operation: SnapshotStoreIoOperation::CreateStagingDirectory,
                        kind: error.kind(),
                    });
                }
            }
        }

        Err(SnapshotStoreError::Io {
            operation: SnapshotStoreIoOperation::CreateStagingDirectory,
            kind: io::ErrorKind::AlreadyExists,
        })
    }

    fn write_and_publish(
        &self,
        manifest: &SnapshotManifest,
        segments: &[&[u8]],
        staging_dir: &Path,
        final_dir: &Path,
    ) -> Result<PublishedSnapshotGeneration, SnapshotStoreError> {
        let mut bytes_by_kind = HashMap::new();
        for bytes in segments {
            let decoded = decode_snapshot_segment_bytes(bytes).map_err(|error| {
                SnapshotStoreError::ManifestSegments(
                    SnapshotManifestSegmentValidationError::SegmentBytes(error),
                )
            })?;
            bytes_by_kind.insert(decoded.envelope().descriptor().kind(), *bytes);
        }

        for segment in manifest.segments_in_deterministic_order() {
            let kind = segment.descriptor().kind();
            let bytes =
                bytes_by_kind
                    .get(&kind)
                    .copied()
                    .ok_or(SnapshotStoreError::ManifestSegments(
                        SnapshotManifestSegmentValidationError::MissingSegmentBytes(kind),
                    ))?;
            fs::write(staging_dir.join(segment.logical_name()), bytes).map_err(|error| {
                SnapshotStoreError::Io {
                    operation: SnapshotStoreIoOperation::WriteSegment,
                    kind: error.kind(),
                }
            })?;
        }

        fs::rename(staging_dir, final_dir).map_err(|error| SnapshotStoreError::Io {
            operation: SnapshotStoreIoOperation::PublishGenerationDirectory,
            kind: error.kind(),
        })?;

        Ok(PublishedSnapshotGeneration {
            generation: manifest.generation(),
            path: final_dir.to_path_buf(),
        })
    }

    fn generation_pointer_temp_path(
        &self,
        snapshots_dir: &Path,
        generation: SnapshotGeneration,
        pointer_kind: GenerationPointerKind,
    ) -> PathBuf {
        let id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
        snapshots_dir.join(format!(
            "{}{}-{}-{id}",
            pointer_kind.temp_prefix(),
            generation.get(),
            std::process::id()
        ))
    }
}

/// Owned segment bytes loaded from a snapshot generation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadedSnapshotSegments {
    generation: SnapshotGeneration,
    generation_path: PathBuf,
    segments: Vec<LoadedSnapshotSegment>,
}

impl LoadedSnapshotSegments {
    #[must_use]
    pub const fn generation(&self) -> SnapshotGeneration {
        self.generation
    }

    #[must_use]
    pub fn generation_path(&self) -> &Path {
        &self.generation_path
    }

    #[must_use]
    pub fn segments(&self) -> &[LoadedSnapshotSegment] {
        &self.segments
    }
}

/// One loaded snapshot segment file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadedSnapshotSegment {
    kind: SnapshotSegmentKind,
    logical_name: String,
    path: PathBuf,
    bytes: Vec<u8>,
}

impl LoadedSnapshotSegment {
    #[must_use]
    pub const fn kind(&self) -> SnapshotSegmentKind {
        self.kind
    }

    #[must_use]
    pub fn logical_name(&self) -> &str {
        &self.logical_name
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// Published generation identity returned after a successful directory rename.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedSnapshotGeneration {
    generation: SnapshotGeneration,
    path: PathBuf,
}

impl PublishedSnapshotGeneration {
    #[must_use]
    pub const fn generation(&self) -> SnapshotGeneration {
        self.generation
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// Filesystem snapshot publishing failures.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SnapshotStoreError {
    ManifestSegments(SnapshotManifestSegmentValidationError),
    UnsafeLogicalName {
        kind: SnapshotSegmentKind,
        logical_name: String,
    },
    CurrentGenerationMismatch {
        expected: SnapshotGeneration,
        actual: SnapshotGeneration,
    },
    LastKnownGoodGenerationMismatch {
        expected: SnapshotGeneration,
        actual: SnapshotGeneration,
    },
    GenerationDirectoryMissing {
        generation: SnapshotGeneration,
        path: PathBuf,
    },
    CurrentGenerationPointerParse(CurrentGenerationPointerParseError),
    LastKnownGoodGenerationPointerParse(CurrentGenerationPointerParseError),
    GenerationAlreadyExists {
        generation: SnapshotGeneration,
        path: PathBuf,
    },
    SegmentFileRead {
        kind: SnapshotSegmentKind,
        logical_name: String,
        path: PathBuf,
        io_kind: io::ErrorKind,
    },
    Io {
        operation: SnapshotStoreIoOperation,
        kind: io::ErrorKind,
    },
}

/// Filesystem operation categories used in `SnapshotStoreError::Io`.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SnapshotStoreIoOperation {
    CreateSnapshotsDirectory,
    CreateStagingDirectory,
    WriteSegment,
    PublishGenerationDirectory,
    WriteCurrentGenerationPointer,
    ReplaceCurrentGenerationPointer,
    ReadCurrentGenerationPointer,
    WriteLastKnownGoodGenerationPointer,
    ReplaceLastKnownGoodGenerationPointer,
    ReadLastKnownGoodGenerationPointer,
}

/// Strict parser failures for project-owned generation pointer files.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CurrentGenerationPointerParseError {
    Empty,
    MissingGenerationPrefix,
    MissingValue,
    InvalidGenerationValue,
    MissingFinalNewline,
    TrailingContent,
}

fn validate_logical_name(
    kind: SnapshotSegmentKind,
    logical_name: &str,
) -> Result<(), SnapshotStoreError> {
    let valid = !logical_name.is_empty()
        && !logical_name.contains('/')
        && !logical_name.contains('\\')
        && !Path::new(logical_name).is_absolute()
        && matches!(
            only_component(logical_name),
            Some(Component::Normal(component)) if component == logical_name
        );

    if valid {
        Ok(())
    } else {
        Err(SnapshotStoreError::UnsafeLogicalName {
            kind,
            logical_name: logical_name.to_string(),
        })
    }
}

fn only_component(path: &str) -> Option<Component<'_>> {
    let mut components = Path::new(path).components();
    let component = components.next()?;
    if components.next().is_none() {
        Some(component)
    } else {
        None
    }
}

fn generation_dir_name(generation: SnapshotGeneration) -> String {
    format!("generation-{}", generation.get())
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GenerationPointerKind {
    Current,
    LastKnownGood,
}

impl GenerationPointerKind {
    fn path(self, snapshots_dir: &Path) -> PathBuf {
        snapshots_dir.join(match self {
            Self::Current => "current",
            Self::LastKnownGood => "last-known-good",
        })
    }

    const fn temp_prefix(self) -> &'static str {
        match self {
            Self::Current => ".current-generation-",
            Self::LastKnownGood => ".last-known-good-generation-",
        }
    }

    const fn write_operation(self) -> SnapshotStoreIoOperation {
        match self {
            Self::Current => SnapshotStoreIoOperation::WriteCurrentGenerationPointer,
            Self::LastKnownGood => SnapshotStoreIoOperation::WriteLastKnownGoodGenerationPointer,
        }
    }

    const fn replace_operation(self) -> SnapshotStoreIoOperation {
        match self {
            Self::Current => SnapshotStoreIoOperation::ReplaceCurrentGenerationPointer,
            Self::LastKnownGood => SnapshotStoreIoOperation::ReplaceLastKnownGoodGenerationPointer,
        }
    }

    const fn read_operation(self) -> SnapshotStoreIoOperation {
        match self {
            Self::Current => SnapshotStoreIoOperation::ReadCurrentGenerationPointer,
            Self::LastKnownGood => SnapshotStoreIoOperation::ReadLastKnownGoodGenerationPointer,
        }
    }

    const fn parse_error(self, error: CurrentGenerationPointerParseError) -> SnapshotStoreError {
        match self {
            Self::Current => SnapshotStoreError::CurrentGenerationPointerParse(error),
            Self::LastKnownGood => SnapshotStoreError::LastKnownGoodGenerationPointerParse(error),
        }
    }

    const fn generation_mismatch_error(
        self,
        expected: SnapshotGeneration,
        actual: SnapshotGeneration,
    ) -> SnapshotStoreError {
        match self {
            Self::Current => SnapshotStoreError::CurrentGenerationMismatch { expected, actual },
            Self::LastKnownGood => {
                SnapshotStoreError::LastKnownGoodGenerationMismatch { expected, actual }
            }
        }
    }
}

fn write_generation_pointer(
    temp_path: &Path,
    generation: SnapshotGeneration,
    operation: SnapshotStoreIoOperation,
) -> Result<(), SnapshotStoreError> {
    fs::write(temp_path, format!("generation={}\n", generation.get())).map_err(|error| {
        SnapshotStoreError::Io {
            operation,
            kind: error.kind(),
        }
    })
}

fn rename_current_generation_pointer(
    temp_path: &Path,
    pointer_path: &Path,
) -> Result<(), SnapshotStoreError> {
    replace_generation_pointer(
        temp_path,
        pointer_path,
        GenerationPointerKind::Current.replace_operation(),
    )
    .map_err(|error| SnapshotStoreError::Io {
        operation: GenerationPointerKind::Current.replace_operation(),
        kind: error.kind(),
    })
}

#[cfg(windows)]
fn rename_last_known_good_generation_pointer(
    temp_path: &Path,
    pointer_path: &Path,
) -> Result<(), SnapshotStoreError> {
    replace_generation_pointer(
        temp_path,
        pointer_path,
        GenerationPointerKind::LastKnownGood.replace_operation(),
    )
    .map_err(|error| SnapshotStoreError::Io {
        operation: GenerationPointerKind::LastKnownGood.replace_operation(),
        kind: error.kind(),
    })
}

#[cfg(windows)]
fn replace_generation_pointer(
    temp_path: &Path,
    pointer_path: &Path,
    operation: SnapshotStoreIoOperation,
) -> io::Result<()> {
    const MOVEFILE_REPLACE_EXISTING: u32 = 0x0000_0001;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(
            existing_file_name: *const u16,
            new_file_name: *const u16,
            flags: u32,
        ) -> i32;
    }

    let temp_metadata = fs::metadata(temp_path)?;
    if !temp_metadata.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{operation:?} temp pointer must be a file"),
        ));
    }

    let existing_file_name = null_terminated_wide_path(temp_path)?;
    let new_file_name = null_terminated_wide_path(pointer_path)?;

    // This narrow Windows FFI exists solely to replace generation pointers
    // without a remove-before-rename crash window.
    let replaced = unsafe {
        MoveFileExW(
            existing_file_name.as_ptr(),
            new_file_name.as_ptr(),
            MOVEFILE_REPLACE_EXISTING,
        )
    };
    if replaced == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(windows))]
fn rename_last_known_good_generation_pointer(
    temp_path: &Path,
    pointer_path: &Path,
) -> Result<(), SnapshotStoreError> {
    replace_generation_pointer(
        temp_path,
        pointer_path,
        GenerationPointerKind::LastKnownGood.replace_operation(),
    )
    .map_err(|error| SnapshotStoreError::Io {
        operation: GenerationPointerKind::LastKnownGood.replace_operation(),
        kind: error.kind(),
    })
}

#[cfg(not(windows))]
fn replace_generation_pointer(
    temp_path: &Path,
    pointer_path: &Path,
    _operation: SnapshotStoreIoOperation,
) -> io::Result<()> {
    fs::rename(temp_path, pointer_path)
}

#[cfg(windows)]
fn null_terminated_wide_path(path: &Path) -> io::Result<Vec<u16>> {
    use std::os::windows::ffi::OsStrExt;

    let mut wide = path.as_os_str().encode_wide().collect::<Vec<_>>();
    if wide.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path contains an interior NUL",
        ));
    }
    wide.push(0);
    Ok(wide)
}

fn parse_generation_pointer(
    contents: &str,
) -> Result<SnapshotGeneration, CurrentGenerationPointerParseError> {
    if contents.is_empty() {
        return Err(CurrentGenerationPointerParseError::Empty);
    }

    let Some(rest) = contents.strip_prefix("generation=") else {
        return Err(CurrentGenerationPointerParseError::MissingGenerationPrefix);
    };

    if let Some(newline_index) = rest.find('\n') {
        if newline_index + 1 != rest.len() {
            return Err(CurrentGenerationPointerParseError::TrailingContent);
        }
    } else {
        return Err(CurrentGenerationPointerParseError::MissingFinalNewline);
    }

    let value_text = rest
        .strip_suffix('\n')
        .expect("newline position was already validated");
    if value_text.contains('\n') {
        return Err(CurrentGenerationPointerParseError::TrailingContent);
    }

    if value_text.is_empty() {
        return Err(CurrentGenerationPointerParseError::MissingValue);
    }

    let value = value_text
        .parse::<u64>()
        .map_err(|_| CurrentGenerationPointerParseError::InvalidGenerationValue)?;
    if value == 0 {
        return Err(CurrentGenerationPointerParseError::InvalidGenerationValue);
    }

    Ok(SnapshotGeneration::new(value))
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::time::{SystemTime, UNIX_EPOCH};

    use ffinder_core_model::{
        FileIdentity, FileKey, ItemId, ItemKind, ItemLifecycle, ItemMetadata, ItemMetadataInput,
        ItemRecord, NameTable, SegmentFormatVersion, SnapshotGeneration, SnapshotManifest,
        SnapshotManifestSegment, SnapshotManifestSegmentValidationError, SnapshotSchemaVersion,
        SnapshotSegmentDescriptor, SnapshotSegmentKind, VolumeKey, VolumeRecord, VolumeTable,
        encode_snapshot_segment_set,
    };

    use super::{CurrentGenerationPointerParseError, SnapshotStore, SnapshotStoreError};

    #[test]
    fn publishes_valid_manifest_segments_to_generation_directory_with_exact_bytes() {
        let root = unique_test_root("publishes_valid_manifest_segments");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            41,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);

        let published = store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("snapshot publish succeeds");

        assert_eq!(published.generation(), SnapshotGeneration::new(41));
        assert_eq!(
            published.path(),
            root.join("snapshots").join("generation-41").as_path()
        );
        for (logical_name, bytes) in [
            ("items.bin", &segments[0]),
            ("names.bin", &segments[1]),
            ("volumes.bin", &segments[2]),
            ("metadata.bin", &segments[3]),
        ] {
            assert_eq!(
                fs::read(published.path().join(logical_name)).expect("segment file exists"),
                *bytes
            );
        }

        remove_test_root(&root);
    }

    #[test]
    fn rejects_unsafe_logical_names_before_writing_final_output() {
        let root = unique_test_root("rejects_unsafe_logical_names");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            42,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "..\\names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);

        let err = store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::UnsafeLogicalName {
                kind: SnapshotSegmentKind::Names,
                logical_name: "..\\names.bin".to_string(),
            }
        );
        assert!(!root.join("snapshots").join("generation-42").exists());

        remove_test_root(&root);
    }

    #[test]
    fn propagates_manifest_segment_validation_errors_without_publishing_final_output() {
        let root = unique_test_root("propagates_manifest_segment_validation_errors");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            43,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);

        let err = store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments[0..3].iter().map(Vec::as_slice),
            )
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::ManifestSegments(
                SnapshotManifestSegmentValidationError::MissingSegmentBytes(
                    SnapshotSegmentKind::Metadata,
                ),
            )
        );
        assert!(!root.join("snapshots").join("generation-43").exists());

        remove_test_root(&root);
    }

    #[test]
    fn rejects_publishing_over_existing_generation_directory() {
        let root = unique_test_root("rejects_existing_generation_directory");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            44,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let final_dir = root.join("snapshots").join("generation-44");
        fs::create_dir_all(&final_dir).expect("existing generation directory");
        fs::write(final_dir.join("keep.txt"), b"keep").expect("existing sentinel");
        let store = SnapshotStore::new(&root);

        let err = store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::GenerationAlreadyExists {
                generation: SnapshotGeneration::new(44),
                path: final_dir.clone(),
            }
        );
        assert_eq!(
            fs::read(final_dir.join("keep.txt")).expect("sentinel remains"),
            b"keep"
        );

        remove_test_root(&root);
    }

    #[test]
    fn pointer_publishes_existing_generation_and_reads_back() {
        let root = unique_test_root("pointer_publishes_existing_generation");
        create_generation_dir(&root, 45);
        let store = SnapshotStore::new(&root);

        store
            .publish_current_generation_pointer(SnapshotGeneration::new(45))
            .expect("pointer publish succeeds");

        assert_eq!(
            fs::read_to_string(root.join("snapshots").join("current"))
                .expect("pointer file is readable"),
            "generation=45\n"
        );
        assert_eq!(
            store
                .read_current_generation_pointer()
                .expect("pointer parses"),
            SnapshotGeneration::new(45)
        );

        remove_test_root(&root);
    }

    #[test]
    fn pointer_rejects_unpublished_generation_without_leaving_temp_file() {
        let root = unique_test_root("pointer_rejects_unpublished_generation");
        let store = SnapshotStore::new(&root);

        let err = store
            .publish_current_generation_pointer(SnapshotGeneration::new(46))
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::GenerationDirectoryMissing {
                generation: SnapshotGeneration::new(46),
                path: root.join("snapshots").join("generation-46"),
            }
        );
        assert!(!root.join("snapshots").join("current").exists());
        assert_no_temp_pointer_files(&root);

        remove_test_root(&root);
    }

    #[test]
    fn pointer_replaces_existing_pointer_between_existing_generations() {
        let root = unique_test_root("pointer_replaces_existing_pointer");
        create_generation_dir(&root, 47);
        create_generation_dir(&root, 48);
        let store = SnapshotStore::new(&root);

        store
            .publish_current_generation_pointer(SnapshotGeneration::new(47))
            .expect("first pointer publish succeeds");
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(48))
            .expect("second pointer publish succeeds");

        assert_eq!(
            store
                .read_current_generation_pointer()
                .expect("replacement pointer parses"),
            SnapshotGeneration::new(48)
        );
        assert_eq!(
            fs::read_to_string(root.join("snapshots").join("current"))
                .expect("pointer file is readable"),
            "generation=48\n"
        );
        assert_no_temp_pointer_files(&root);

        remove_test_root(&root);
    }

    #[test]
    fn pointer_failed_publish_replacement_keeps_existing_pointer_and_removes_temp() {
        let root = unique_test_root("pointer_failed_publish_replacement");
        create_generation_dir(&root, 47);
        create_generation_dir(&root, 48);
        let store = SnapshotStore::new(&root);
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(47))
            .expect("first pointer publish succeeds");

        let err = store
            .publish_current_generation_pointer_with_replacer(
                SnapshotGeneration::new(48),
                |_, _| {
                    Err(SnapshotStoreError::Io {
                        operation: super::SnapshotStoreIoOperation::ReplaceCurrentGenerationPointer,
                        kind: std::io::ErrorKind::PermissionDenied,
                    })
                },
            )
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::Io {
                operation: super::SnapshotStoreIoOperation::ReplaceCurrentGenerationPointer,
                kind: std::io::ErrorKind::PermissionDenied,
            }
        );
        assert_eq!(
            fs::read_to_string(root.join("snapshots").join("current"))
                .expect("existing pointer remains readable"),
            "generation=47\n"
        );
        assert_no_temp_pointer_files(&root);

        remove_test_root(&root);
    }

    #[cfg(windows)]
    #[test]
    fn pointer_failed_replacement_keeps_existing_pointer() {
        let root = unique_test_root("pointer_failed_replacement_keeps_existing");
        let snapshots_dir = root.join("snapshots");
        fs::create_dir_all(&snapshots_dir).expect("snapshots directory exists");
        let pointer_path = snapshots_dir.join("current");
        let temp_path = snapshots_dir.join(".current-generation-invalid-temp");
        fs::write(&pointer_path, "generation=47\n").expect("existing pointer writes");
        fs::create_dir(&temp_path).expect("invalid temp path exists");

        let err = super::rename_current_generation_pointer(&temp_path, &pointer_path).unwrap_err();

        assert!(matches!(
            err,
            SnapshotStoreError::Io {
                operation: super::SnapshotStoreIoOperation::ReplaceCurrentGenerationPointer,
                ..
            }
        ));
        assert_eq!(
            fs::read_to_string(&pointer_path).expect("existing pointer remains readable"),
            "generation=47\n"
        );
        assert!(temp_path.is_dir());

        remove_test_root(&root);
    }

    #[test]
    fn pointer_rejects_malformed_contents_with_structured_parse_errors() {
        let root = unique_test_root("pointer_rejects_malformed_contents");
        let store = SnapshotStore::new(&root);

        assert_eq!(
            store.read_current_generation_pointer().unwrap_err(),
            SnapshotStoreError::Io {
                operation: super::SnapshotStoreIoOperation::ReadCurrentGenerationPointer,
                kind: std::io::ErrorKind::NotFound,
            }
        );

        for (content, expected) in [
            ("", CurrentGenerationPointerParseError::Empty),
            (
                "generation=\n",
                CurrentGenerationPointerParseError::MissingValue,
            ),
            (
                "current=49\n",
                CurrentGenerationPointerParseError::MissingGenerationPrefix,
            ),
            (
                "generation=abc\n",
                CurrentGenerationPointerParseError::InvalidGenerationValue,
            ),
            (
                "generation=0\n",
                CurrentGenerationPointerParseError::InvalidGenerationValue,
            ),
            (
                "generation=-1\n",
                CurrentGenerationPointerParseError::InvalidGenerationValue,
            ),
            (
                "generation=49",
                CurrentGenerationPointerParseError::MissingFinalNewline,
            ),
            (
                "generation=49\nextra",
                CurrentGenerationPointerParseError::TrailingContent,
            ),
        ] {
            write_pointer_file(&root, content);

            assert_eq!(
                store.read_current_generation_pointer().unwrap_err(),
                SnapshotStoreError::CurrentGenerationPointerParse(expected),
                "content {content:?}"
            );
        }

        remove_test_root(&root);
    }

    #[test]
    fn last_known_good_pointer_publishes_existing_generation_and_reads_back() {
        let root = unique_test_root("last_known_good_pointer_publishes_existing_generation");
        create_generation_dir(&root, 51);
        let store = SnapshotStore::new(&root);

        store
            .publish_last_known_good_generation_pointer(SnapshotGeneration::new(51))
            .expect("LKG pointer publish succeeds");

        assert_eq!(
            fs::read_to_string(root.join("snapshots").join("last-known-good"))
                .expect("LKG pointer file is readable"),
            "generation=51\n"
        );
        assert_eq!(
            store
                .read_last_known_good_generation_pointer()
                .expect("LKG pointer parses"),
            SnapshotGeneration::new(51)
        );

        remove_test_root(&root);
    }

    #[test]
    fn last_known_good_pointer_rejects_missing_generation_without_temp_files() {
        let root = unique_test_root("last_known_good_pointer_rejects_missing_generation");
        let store = SnapshotStore::new(&root);

        let err = store
            .publish_last_known_good_generation_pointer(SnapshotGeneration::new(52))
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::GenerationDirectoryMissing {
                generation: SnapshotGeneration::new(52),
                path: root.join("snapshots").join("generation-52"),
            }
        );
        assert!(!root.join("snapshots").join("last-known-good").exists());
        assert_no_last_known_good_temp_pointer_files(&root);

        remove_test_root(&root);
    }

    #[test]
    fn last_known_good_pointer_replaces_existing_pointer_between_existing_generations() {
        let root = unique_test_root("last_known_good_pointer_replaces_existing_pointer");
        create_generation_dir(&root, 53);
        create_generation_dir(&root, 54);
        let store = SnapshotStore::new(&root);

        store
            .publish_last_known_good_generation_pointer(SnapshotGeneration::new(53))
            .expect("first LKG pointer publish succeeds");
        store
            .publish_last_known_good_generation_pointer(SnapshotGeneration::new(54))
            .expect("second LKG pointer publish succeeds");

        assert_eq!(
            store
                .read_last_known_good_generation_pointer()
                .expect("replacement LKG pointer parses"),
            SnapshotGeneration::new(54)
        );
        assert_eq!(
            fs::read_to_string(root.join("snapshots").join("last-known-good"))
                .expect("LKG pointer file is readable"),
            "generation=54\n"
        );
        assert_no_last_known_good_temp_pointer_files(&root);

        remove_test_root(&root);
    }

    #[test]
    fn last_known_good_pointer_rejects_malformed_contents_with_structured_parse_errors() {
        let root = unique_test_root("last_known_good_pointer_rejects_malformed_contents");
        let store = SnapshotStore::new(&root);

        assert_eq!(
            store.read_last_known_good_generation_pointer().unwrap_err(),
            SnapshotStoreError::Io {
                operation: super::SnapshotStoreIoOperation::ReadLastKnownGoodGenerationPointer,
                kind: std::io::ErrorKind::NotFound,
            }
        );

        for (content, expected) in [
            ("", CurrentGenerationPointerParseError::Empty),
            (
                "generation=\n",
                CurrentGenerationPointerParseError::MissingValue,
            ),
            (
                "last-known-good=55\n",
                CurrentGenerationPointerParseError::MissingGenerationPrefix,
            ),
            (
                "generation=abc\n",
                CurrentGenerationPointerParseError::InvalidGenerationValue,
            ),
            (
                "generation=0\n",
                CurrentGenerationPointerParseError::InvalidGenerationValue,
            ),
            (
                "generation=-1\n",
                CurrentGenerationPointerParseError::InvalidGenerationValue,
            ),
            (
                "generation=55",
                CurrentGenerationPointerParseError::MissingFinalNewline,
            ),
            (
                "generation=55\nextra",
                CurrentGenerationPointerParseError::TrailingContent,
            ),
        ] {
            write_last_known_good_pointer_file(&root, content);

            assert_eq!(
                store.read_last_known_good_generation_pointer().unwrap_err(),
                SnapshotStoreError::LastKnownGoodGenerationPointerParse(expected),
                "content {content:?}"
            );
        }

        remove_test_root(&root);
    }

    #[test]
    fn load_current_published_generation_segments_with_exact_bytes_in_deterministic_order() {
        let root = unique_test_root("load_current_published_generation_segments");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            61,
            [
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("snapshot publish succeeds");
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(61))
            .expect("current pointer publishes");

        let loaded = store
            .load_current_snapshot_segments(&manifest, expected_schema)
            .expect("current snapshot segments load");

        assert_eq!(loaded.generation(), SnapshotGeneration::new(61));
        assert_eq!(
            loaded.generation_path(),
            root.join("snapshots").join("generation-61").as_path()
        );
        let expected = [
            (SnapshotSegmentKind::Items, "items.bin", &segments[1]),
            (SnapshotSegmentKind::Names, "names.bin", &segments[3]),
            (SnapshotSegmentKind::Volumes, "volumes.bin", &segments[2]),
            (SnapshotSegmentKind::Metadata, "metadata.bin", &segments[0]),
        ];
        assert_eq!(loaded.segments().len(), expected.len());
        for (loaded_segment, (kind, logical_name, expected_bytes)) in
            loaded.segments().iter().zip(expected)
        {
            assert_eq!(loaded_segment.kind(), kind);
            assert_eq!(loaded_segment.logical_name(), logical_name);
            assert_eq!(
                loaded_segment.path(),
                root.join("snapshots")
                    .join("generation-61")
                    .join(logical_name)
                    .as_path()
            );
            assert_eq!(loaded_segment.bytes(), expected_bytes.as_slice());
        }

        remove_test_root(&root);
    }

    #[test]
    fn load_current_rejects_pointer_generation_mismatch() {
        let root = unique_test_root("load_current_rejects_pointer_generation_mismatch");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            62,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("snapshot publish succeeds");
        create_generation_dir(&root, 63);
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(63))
            .expect("mismatched current pointer publishes");

        let err = store
            .load_current_snapshot_segments(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::CurrentGenerationMismatch {
                expected: SnapshotGeneration::new(62),
                actual: SnapshotGeneration::new(63),
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn load_current_rejects_missing_generation_directory() {
        let root = unique_test_root("load_current_rejects_missing_generation_directory");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, _segments) = fixture_manifest_and_segments(
            expected_schema,
            64,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        write_pointer_file(&root, "generation=64\n");

        let err = store
            .load_current_snapshot_segments(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::GenerationDirectoryMissing {
                generation: SnapshotGeneration::new(64),
                path: root.join("snapshots").join("generation-64"),
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn load_current_rejects_missing_segment_file_without_partial_success() {
        let root = unique_test_root("load_current_rejects_missing_segment_file");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            65,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        let published = store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("snapshot publish succeeds");
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(65))
            .expect("current pointer publishes");
        fs::remove_file(published.path().join("volumes.bin")).expect("segment file removed");

        let err = store
            .load_current_snapshot_segments(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::SegmentFileRead {
                kind: SnapshotSegmentKind::Volumes,
                logical_name: "volumes.bin".to_string(),
                path: published.path().join("volumes.bin"),
                io_kind: std::io::ErrorKind::NotFound,
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn load_current_rejects_corrupt_loaded_segment_bytes() {
        let root = unique_test_root("load_current_rejects_corrupt_loaded_segment_bytes");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            66,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        let published = store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("snapshot publish succeeds");
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(66))
            .expect("current pointer publishes");
        fs::write(published.path().join("names.bin"), b"bad").expect("corrupt segment writes");

        let err = store
            .load_current_snapshot_segments(&manifest, expected_schema)
            .unwrap_err();

        assert!(matches!(
            err,
            SnapshotStoreError::ManifestSegments(
                SnapshotManifestSegmentValidationError::SegmentBytes(_)
            )
        ));

        remove_test_root(&root);
    }

    #[test]
    fn load_current_rejects_unsafe_manifest_logical_names_before_path_traversal() {
        let root = unique_test_root("load_current_rejects_unsafe_manifest_logical_names");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            67,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "..\\outside-names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let generation_dir = root.join("snapshots").join("generation-67");
        fs::create_dir_all(&generation_dir).expect("generation directory exists");
        fs::write(generation_dir.join("items.bin"), &segments[0]).expect("items writes");
        fs::write(
            root.join("snapshots").join("outside-names.bin"),
            &segments[1],
        )
        .expect("outside traversal target writes");
        fs::write(generation_dir.join("volumes.bin"), &segments[2]).expect("volumes writes");
        fs::write(generation_dir.join("metadata.bin"), &segments[3]).expect("metadata writes");
        write_pointer_file(&root, "generation=67\n");
        let store = SnapshotStore::new(&root);

        let err = store
            .load_current_snapshot_segments(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::UnsafeLogicalName {
                kind: SnapshotSegmentKind::Names,
                logical_name: "..\\outside-names.bin".to_string(),
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn load_last_known_good_published_generation_segments_with_exact_bytes_in_deterministic_order()
    {
        let root = unique_test_root("load_last_known_good_published_generation_segments");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            71,
            [
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("snapshot publish succeeds");
        store
            .publish_last_known_good_generation_pointer(SnapshotGeneration::new(71))
            .expect("LKG pointer publishes");

        let loaded = store
            .load_last_known_good_snapshot_segments(&manifest, expected_schema)
            .expect("LKG snapshot segments load");

        assert_eq!(loaded.generation(), SnapshotGeneration::new(71));
        assert_eq!(
            loaded.generation_path(),
            root.join("snapshots").join("generation-71").as_path()
        );
        let expected = [
            (SnapshotSegmentKind::Items, "items.bin", &segments[1]),
            (SnapshotSegmentKind::Names, "names.bin", &segments[3]),
            (SnapshotSegmentKind::Volumes, "volumes.bin", &segments[2]),
            (SnapshotSegmentKind::Metadata, "metadata.bin", &segments[0]),
        ];
        assert_eq!(loaded.segments().len(), expected.len());
        for (loaded_segment, (kind, logical_name, expected_bytes)) in
            loaded.segments().iter().zip(expected)
        {
            assert_eq!(loaded_segment.kind(), kind);
            assert_eq!(loaded_segment.logical_name(), logical_name);
            assert_eq!(
                loaded_segment.path(),
                root.join("snapshots")
                    .join("generation-71")
                    .join(logical_name)
                    .as_path()
            );
            assert_eq!(loaded_segment.bytes(), expected_bytes.as_slice());
        }

        remove_test_root(&root);
    }

    #[test]
    fn load_last_known_good_rejects_pointer_generation_mismatch() {
        let root = unique_test_root("load_last_known_good_rejects_pointer_generation_mismatch");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            72,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("snapshot publish succeeds");
        create_generation_dir(&root, 73);
        store
            .publish_last_known_good_generation_pointer(SnapshotGeneration::new(73))
            .expect("mismatched LKG pointer publishes");

        let err = store
            .load_last_known_good_snapshot_segments(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::LastKnownGoodGenerationMismatch {
                expected: SnapshotGeneration::new(72),
                actual: SnapshotGeneration::new(73),
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn load_last_known_good_rejects_missing_generation_directory() {
        let root = unique_test_root("load_last_known_good_rejects_missing_generation_directory");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, _segments) = fixture_manifest_and_segments(
            expected_schema,
            74,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        write_last_known_good_pointer_file(&root, "generation=74\n");

        let err = store
            .load_last_known_good_snapshot_segments(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::GenerationDirectoryMissing {
                generation: SnapshotGeneration::new(74),
                path: root.join("snapshots").join("generation-74"),
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn load_last_known_good_rejects_missing_segment_file_without_partial_success() {
        let root = unique_test_root("load_last_known_good_rejects_missing_segment_file");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            75,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        let published = store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("snapshot publish succeeds");
        store
            .publish_last_known_good_generation_pointer(SnapshotGeneration::new(75))
            .expect("LKG pointer publishes");
        fs::remove_file(published.path().join("volumes.bin")).expect("segment file removed");

        let err = store
            .load_last_known_good_snapshot_segments(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::SegmentFileRead {
                kind: SnapshotSegmentKind::Volumes,
                logical_name: "volumes.bin".to_string(),
                path: published.path().join("volumes.bin"),
                io_kind: std::io::ErrorKind::NotFound,
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn load_last_known_good_rejects_corrupt_loaded_segment_bytes() {
        let root = unique_test_root("load_last_known_good_rejects_corrupt_loaded_segment_bytes");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            76,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        let published = store
            .publish_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("snapshot publish succeeds");
        store
            .publish_last_known_good_generation_pointer(SnapshotGeneration::new(76))
            .expect("LKG pointer publishes");
        fs::write(published.path().join("names.bin"), b"bad").expect("corrupt segment writes");

        let err = store
            .load_last_known_good_snapshot_segments(&manifest, expected_schema)
            .unwrap_err();

        assert!(matches!(
            err,
            SnapshotStoreError::ManifestSegments(
                SnapshotManifestSegmentValidationError::SegmentBytes(_)
            )
        ));

        remove_test_root(&root);
    }

    #[test]
    fn load_last_known_good_rejects_unsafe_manifest_logical_names_before_path_traversal() {
        let root = unique_test_root("load_last_known_good_rejects_unsafe_manifest_logical_names");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            77,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "..\\outside-names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let generation_dir = root.join("snapshots").join("generation-77");
        fs::create_dir_all(&generation_dir).expect("generation directory exists");
        fs::write(generation_dir.join("items.bin"), &segments[0]).expect("items writes");
        fs::write(
            root.join("snapshots").join("outside-names.bin"),
            &segments[1],
        )
        .expect("outside traversal target writes");
        fs::write(generation_dir.join("volumes.bin"), &segments[2]).expect("volumes writes");
        fs::write(generation_dir.join("metadata.bin"), &segments[3]).expect("metadata writes");
        write_last_known_good_pointer_file(&root, "generation=77\n");
        let store = SnapshotStore::new(&root);

        let err = store
            .load_last_known_good_snapshot_segments(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::UnsafeLogicalName {
                kind: SnapshotSegmentKind::Names,
                logical_name: "..\\outside-names.bin".to_string(),
            }
        );

        remove_test_root(&root);
    }

    fn fixture_manifest_and_segments(
        expected_schema: SnapshotSchemaVersion,
        generation: u64,
        logical_names: [(SnapshotSegmentKind, &str); 4],
    ) -> (SnapshotManifest, Vec<Vec<u8>>) {
        let mut names = NameTable::new();
        names.intern("README.md");
        let mut volumes = VolumeTable::new();
        let volume_id = volumes
            .intern(VolumeRecord::new(
                VolumeKey::new("fixture-volume"),
                r"C:",
                FileKey::Ntfs64(5),
            ))
            .expect("volume inserts");
        let item_rows = vec![ItemRecord::new(
            ItemId::new(1),
            FileIdentity::new(volume_id, FileKey::Ntfs64(100)),
        )];
        let metadata_rows = vec![ItemMetadata::new(ItemMetadataInput {
            item_id: ItemId::new(1),
            volume_id,
            file_key: FileKey::Ntfs64(100),
            parent_file_key: Some(FileKey::Ntfs64(5)),
            name: "README.md".to_string(),
            kind: ItemKind::File,
            size_bytes: 64,
            attributes: 0x20,
            lifecycle: ItemLifecycle::Active,
        })];
        let generation = SnapshotGeneration::new(generation);
        let format_version = SegmentFormatVersion::new(1);
        let segment_set = encode_snapshot_segment_set(
            generation,
            format_version,
            &item_rows,
            &names,
            &volumes,
            &metadata_rows,
        )
        .expect("segment set encodes");
        let manifest_segments = logical_names
            .iter()
            .map(|(kind, logical_name)| {
                SnapshotManifestSegment::new(
                    SnapshotSegmentDescriptor::new(*kind, generation, format_version),
                    *logical_name,
                )
            })
            .collect();
        let manifest = SnapshotManifest::with_segments(
            expected_schema,
            generation,
            manifest_segments,
            Vec::new(),
        );
        let segments = logical_names
            .iter()
            .map(|(kind, _)| {
                segment_set
                    .segment(*kind)
                    .expect("required segment exists")
                    .bytes()
                    .to_vec()
            })
            .collect();

        (manifest, segments)
    }

    fn unique_test_root(test_name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_nanos();
        std::env::temp_dir().join(format!(
            "ffinder-index-store-{test_name}-{}-{nanos}",
            std::process::id()
        ))
    }

    fn remove_test_root(root: &Path) {
        if root.exists() {
            fs::remove_dir_all(root).expect("test root cleanup");
        }
    }

    fn create_generation_dir(root: &Path, generation: u64) {
        fs::create_dir_all(
            root.join("snapshots")
                .join(format!("generation-{generation}")),
        )
        .expect("generation directory exists");
    }

    fn write_pointer_file(root: &Path, content: &str) {
        let snapshots_dir = root.join("snapshots");
        fs::create_dir_all(&snapshots_dir).expect("snapshots directory exists");
        fs::write(snapshots_dir.join("current"), content).expect("pointer file writes");
    }

    fn write_last_known_good_pointer_file(root: &Path, content: &str) {
        let snapshots_dir = root.join("snapshots");
        fs::create_dir_all(&snapshots_dir).expect("snapshots directory exists");
        fs::write(snapshots_dir.join("last-known-good"), content).expect("LKG pointer file writes");
    }

    fn assert_no_temp_pointer_files(root: &Path) {
        let snapshots_dir = root.join("snapshots");
        if !snapshots_dir.exists() {
            return;
        }

        let temp_files = fs::read_dir(&snapshots_dir)
            .expect("snapshots directory reads")
            .map(|entry| entry.expect("directory entry reads").file_name())
            .filter(|name| name.to_string_lossy().starts_with(".current-generation-"))
            .collect::<Vec<_>>();
        assert_eq!(temp_files, Vec::<std::ffi::OsString>::new());
    }

    fn assert_no_last_known_good_temp_pointer_files(root: &Path) {
        let snapshots_dir = root.join("snapshots");
        if !snapshots_dir.exists() {
            return;
        }

        let temp_files = fs::read_dir(&snapshots_dir)
            .expect("snapshots directory reads")
            .map(|entry| entry.expect("directory entry reads").file_name())
            .filter(|name| {
                name.to_string_lossy()
                    .starts_with(".last-known-good-generation-")
            })
            .collect::<Vec<_>>();
        assert_eq!(temp_files, Vec::<std::ffi::OsString>::new());
    }
}
