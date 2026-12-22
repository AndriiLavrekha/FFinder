pub mod folder_cache;
use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use ffinder_core_model::{
    CheckpointDurability, DirtyVolumeReason, DirtyVolumeState, FileIdentity, FileKey,
    JournalCheckpoint, JournalReplayApplyResult, JournalReplayBatch, JournalReplayCycleOutcome,
    JournalReplayError, MutableSnapshotModel, SegmentFormatVersion, SegmentPayloadChecksum,
    SnapshotGeneration, SnapshotManifest, SnapshotManifestSegment,
    SnapshotManifestSegmentValidationError, SnapshotSchemaVersion, SnapshotSegmentDescriptor,
    SnapshotSegmentKind, SnapshotSegmentSetDecodeError, SnapshotSegmentSetEncodeError,
    UpdateLogEntry, UpdateLogEntryClass, UpdateLogEntryKind, UpdateLogReplayPlan,
    UpdateLogValidationError, UpdateSequenceNumber, VolumeId, VolumeKey,
    decode_snapshot_segment_bytes, decode_snapshot_segment_set, encode_snapshot_segment_set,
    plan_update_log_replay, validate_snapshot_manifest_segments, validate_update_log_entries,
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

    pub fn publish_current_snapshot_generation<'a, I>(
        &self,
        manifest: &SnapshotManifest,
        expected_schema: SnapshotSchemaVersion,
        segments: I,
    ) -> Result<PublishedSnapshotGeneration, SnapshotStoreError>
    where
        I: IntoIterator<Item = &'a [u8]>,
    {
        let published = self.publish_snapshot_generation(manifest, expected_schema, segments)?;
        self.publish_current_generation_pointer(manifest.generation())?;
        Ok(published)
    }

    pub fn publish_last_known_good_snapshot_generation<'a, I>(
        &self,
        manifest: &SnapshotManifest,
        expected_schema: SnapshotSchemaVersion,
        segments: I,
    ) -> Result<PublishedSnapshotGeneration, SnapshotStoreError>
    where
        I: IntoIterator<Item = &'a [u8]>,
    {
        let published = self.publish_snapshot_generation(manifest, expected_schema, segments)?;
        self.publish_last_known_good_generation_pointer(manifest.generation())?;
        Ok(published)
    }

    pub fn publish_replayed_current_snapshot_generation(
        &self,
        current: &LoadedSnapshotSegments,
        expected_schema: SnapshotSchemaVersion,
        replay: &JournalReplayBatch,
    ) -> Result<PublishedReplaySnapshotGeneration, SnapshotStoreError> {
        let decoded = decode_snapshot_segment_set(
            current.segments().iter().map(LoadedSnapshotSegment::bytes),
            current.generation(),
            loaded_segment_format_version(current)?,
        )
        .map_err(SnapshotStoreError::SnapshotSegmentSetDecode)?;

        let mut model = MutableSnapshotModel::new(
            current.generation(),
            decoded.item_rows().to_vec(),
            decoded.metadata_rows().to_vec(),
        );
        let replay_result = model
            .apply_journal_replay_batch(replay)
            .map_err(SnapshotStoreError::JournalReplay)?;

        let target_generation = match &replay_result {
            JournalReplayApplyResult::Applied {
                target_generation, ..
            } => *target_generation,
            JournalReplayApplyResult::UpToDate { .. } => current.generation(),
        };
        let snapshot_generation = match &replay_result {
            JournalReplayApplyResult::Applied { .. } => {
                let segment_set = encode_snapshot_segment_set(
                    target_generation,
                    decoded.format_version(),
                    model.item_rows(),
                    decoded.names(),
                    decoded.volumes(),
                    model.metadata_rows(),
                )
                .map_err(SnapshotStoreError::SnapshotSegmentSetEncode)?;
                let manifest = replay_manifest_from_loaded_segments(
                    current,
                    expected_schema,
                    target_generation,
                    decoded.format_version(),
                    replay.target_checkpoint().clone(),
                );
                self.publish_current_snapshot_generation(
                    &manifest,
                    expected_schema,
                    segment_set
                        .segments()
                        .iter()
                        .map(ffinder_core_model::OwnedSnapshotSegmentBytes::bytes),
                )?
            }
            JournalReplayApplyResult::UpToDate { .. } => PublishedSnapshotGeneration {
                generation: current.generation(),
                path: current.generation_path().to_path_buf(),
            },
        };
        let checkpoint_file =
            self.publish_replay_checkpoint(&replay_result, snapshot_generation.generation())?;

        Ok(PublishedReplaySnapshotGeneration {
            snapshot_generation,
            checkpoint_file,
            replay_result,
        })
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
        self.publish_last_known_good_generation_pointer_with_replacer(
            generation,
            rename_last_known_good_generation_pointer,
        )
    }

    fn publish_last_known_good_generation_pointer_with_replacer<F>(
        &self,
        generation: SnapshotGeneration,
        replace_pointer: F,
    ) -> Result<(), SnapshotStoreError>
    where
        F: FnOnce(&Path, &Path) -> Result<(), SnapshotStoreError>,
    {
        self.publish_generation_pointer_with_replacer(
            generation,
            GenerationPointerKind::LastKnownGood,
            replace_pointer,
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

    pub fn append_update_log_entries(
        &self,
        entries: &[UpdateLogEntry],
    ) -> Result<UpdateLogAppend, SnapshotStoreError> {
        validate_update_log_entries(entries).map_err(SnapshotStoreError::UpdateLogValidation)?;

        let existing_entries = self.read_update_log_entries()?;
        let mut combined = existing_entries;
        combined.extend_from_slice(entries);
        validate_update_log_entries(&combined).map_err(SnapshotStoreError::UpdateLogValidation)?;

        let path = self.update_log_path();
        if entries.is_empty() {
            return Ok(UpdateLogAppend {
                path,
                entries_appended: 0,
                first_sequence: None,
                last_sequence: None,
            });
        }

        let wal_dir = self.root.join("wal");
        fs::create_dir_all(&wal_dir).map_err(|error| SnapshotStoreError::Io {
            operation: SnapshotStoreIoOperation::CreateUpdateLogDirectory,
            kind: error.kind(),
        })?;

        let mut append_bytes = Vec::new();
        for entry in entries {
            append_bytes.extend_from_slice(&encode_update_log_record(entry)?);
        }

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .map_err(|error| SnapshotStoreError::Io {
                operation: SnapshotStoreIoOperation::OpenUpdateLogAppend,
                kind: error.kind(),
            })?;
        file.write_all(&append_bytes)
            .map_err(|error| SnapshotStoreError::Io {
                operation: SnapshotStoreIoOperation::WriteUpdateLog,
                kind: error.kind(),
            })?;

        Ok(UpdateLogAppend {
            path,
            entries_appended: entries.len(),
            first_sequence: entries.first().map(UpdateLogEntry::sequence),
            last_sequence: entries.last().map(UpdateLogEntry::sequence),
        })
    }

    pub fn read_update_log_entries(&self) -> Result<Vec<UpdateLogEntry>, SnapshotStoreError> {
        let path = self.update_log_path();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => {
                return Err(SnapshotStoreError::Io {
                    operation: SnapshotStoreIoOperation::ReadUpdateLog,
                    kind: error.kind(),
                });
            }
        };

        decode_update_log_records(&bytes).map_err(SnapshotStoreError::UpdateLogDecode)
    }

    pub fn publish_checkpoint_file(
        &self,
        checkpoint_generation: SnapshotGeneration,
        durable_snapshot_generation: SnapshotGeneration,
        journal_checkpoints: &[JournalCheckpoint],
    ) -> Result<PublishedCheckpointFile, SnapshotStoreError> {
        self.publish_checkpoint_file_with_replacer(
            checkpoint_generation,
            durable_snapshot_generation,
            journal_checkpoints,
            rename_checkpoint_file,
        )
    }

    pub fn publish_replay_checkpoint(
        &self,
        replay: &JournalReplayApplyResult,
        durable_snapshot_generation: SnapshotGeneration,
    ) -> Result<PublishedCheckpointFile, SnapshotStoreError> {
        match replay {
            JournalReplayApplyResult::Applied {
                target_generation,
                checkpoint,
                ..
            } => self.publish_checkpoint_file(
                *target_generation,
                durable_snapshot_generation,
                std::slice::from_ref(checkpoint),
            ),
            JournalReplayApplyResult::UpToDate { checkpoint } => self.publish_checkpoint_file(
                durable_snapshot_generation,
                durable_snapshot_generation,
                std::slice::from_ref(checkpoint),
            ),
        }
    }

    fn publish_checkpoint_file_with_replacer<F>(
        &self,
        checkpoint_generation: SnapshotGeneration,
        durable_snapshot_generation: SnapshotGeneration,
        journal_checkpoints: &[JournalCheckpoint],
        replace_checkpoint: F,
    ) -> Result<PublishedCheckpointFile, SnapshotStoreError>
    where
        F: FnOnce(&Path, &Path) -> Result<(), SnapshotStoreError>,
    {
        let durability =
            CheckpointDurability::new(checkpoint_generation, durable_snapshot_generation);
        if !durability.is_durable() {
            return Err(SnapshotStoreError::CheckpointAfterDurableSnapshot {
                checkpoint: checkpoint_generation,
                durable_snapshot: durable_snapshot_generation,
            });
        }

        let checkpoints_dir = self.root.join("checkpoints");
        fs::create_dir_all(&checkpoints_dir).map_err(|error| SnapshotStoreError::Io {
            operation: SnapshotStoreIoOperation::CreateCheckpointDirectory,
            kind: error.kind(),
        })?;

        let path = self.checkpoint_file_path();
        let temp_path = self.checkpoint_file_temp_path(&checkpoints_dir, checkpoint_generation);
        let bytes = encode_checkpoint_file(
            checkpoint_generation,
            durable_snapshot_generation,
            journal_checkpoints,
        );
        let result = fs::write(&temp_path, bytes)
            .map_err(|error| SnapshotStoreError::Io {
                operation: SnapshotStoreIoOperation::WriteCheckpointFile,
                kind: error.kind(),
            })
            .and_then(|()| replace_checkpoint(&temp_path, &path));
        if result.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        result?;

        Ok(PublishedCheckpointFile {
            path,
            checkpoint_generation,
            durable_snapshot_generation,
            journal_checkpoints: journal_checkpoints.to_vec(),
        })
    }

    pub fn read_checkpoint_file(&self) -> Result<Option<LoadedCheckpointFile>, SnapshotStoreError> {
        let path = self.checkpoint_file_path();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(SnapshotStoreError::Io {
                    operation: SnapshotStoreIoOperation::ReadCheckpointFile,
                    kind: error.kind(),
                });
            }
        };

        let decoded =
            decode_checkpoint_file(&bytes).map_err(SnapshotStoreError::CheckpointFileDecode)?;
        Ok(Some(LoadedCheckpointFile {
            path,
            checkpoint_generation: decoded.checkpoint_generation,
            durable_snapshot_generation: decoded.durable_snapshot_generation,
            journal_checkpoints: decoded.journal_checkpoints,
        }))
    }

    pub fn publish_dirty_volume_state(
        &self,
        state: &DirtyVolumeState,
    ) -> Result<PublishedDirtyVolumeState, SnapshotStoreError> {
        self.publish_dirty_volume_state_with_replacer(state, rename_dirty_volume_file)
    }

    pub fn publish_dirty_volume_state_from_replay_outcome(
        &self,
        outcome: &JournalReplayCycleOutcome,
    ) -> Result<Option<PublishedDirtyVolumeState>, SnapshotStoreError> {
        match outcome {
            JournalReplayCycleOutcome::Dirty(state) => {
                self.publish_dirty_volume_state(state).map(Some)
            }
            JournalReplayCycleOutcome::UpToDate { .. } | JournalReplayCycleOutcome::Applied(_) => {
                Ok(None)
            }
        }
    }

    fn publish_dirty_volume_state_with_replacer<F>(
        &self,
        state: &DirtyVolumeState,
        replace_dirty_volume: F,
    ) -> Result<PublishedDirtyVolumeState, SnapshotStoreError>
    where
        F: FnOnce(&Path, &Path) -> Result<(), SnapshotStoreError>,
    {
        let state_dir = self.root.join("state");
        fs::create_dir_all(&state_dir).map_err(|error| SnapshotStoreError::Io {
            operation: SnapshotStoreIoOperation::CreateDirtyVolumeDirectory,
            kind: error.kind(),
        })?;

        let path = self.dirty_volume_file_path();
        let temp_path = self.dirty_volume_file_temp_path(&state_dir);
        let bytes = encode_dirty_volume_file(state);
        let result = fs::write(&temp_path, bytes)
            .map_err(|error| SnapshotStoreError::Io {
                operation: SnapshotStoreIoOperation::WriteDirtyVolumeFile,
                kind: error.kind(),
            })
            .and_then(|()| replace_dirty_volume(&temp_path, &path));
        if result.is_err() {
            let _ = fs::remove_file(&temp_path);
        }
        result?;

        Ok(PublishedDirtyVolumeState {
            path,
            state: state.clone(),
        })
    }

    pub fn read_dirty_volume_state(
        &self,
    ) -> Result<Option<LoadedDirtyVolumeState>, SnapshotStoreError> {
        let path = self.dirty_volume_file_path();
        let bytes = match fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(SnapshotStoreError::Io {
                    operation: SnapshotStoreIoOperation::ReadDirtyVolumeFile,
                    kind: error.kind(),
                });
            }
        };

        let state =
            decode_dirty_volume_file(&bytes).map_err(SnapshotStoreError::DirtyVolumeFileDecode)?;
        Ok(Some(LoadedDirtyVolumeState { path, state }))
    }

    pub fn observe_current_recovery_inputs(
        &self,
        manifest: &SnapshotManifest,
        expected_schema: SnapshotSchemaVersion,
    ) -> Result<ObservedRecoveryInputs, SnapshotStoreError> {
        let current_snapshot = self.load_current_snapshot_segments(manifest, expected_schema)?;
        let checkpoint_file = self.read_checkpoint_file()?;
        if let Some(checkpoint_file) = &checkpoint_file {
            if checkpoint_file.durable_snapshot_generation() != current_snapshot.generation() {
                return Err(SnapshotStoreError::CheckpointDurableSnapshotMismatch {
                    current: current_snapshot.generation(),
                    checkpoint_durable: checkpoint_file.durable_snapshot_generation(),
                });
            }
        }

        let update_log_entries = self.read_update_log_entries()?;
        let replay_plan =
            plan_update_log_replay(current_snapshot.generation(), &update_log_entries)
                .map_err(SnapshotStoreError::UpdateLogValidation)?;

        Ok(ObservedRecoveryInputs {
            current_snapshot,
            checkpoint_file,
            update_log_entries,
            replay_plan,
        })
    }

    pub fn select_recovery_snapshot_segments(
        &self,
        current_manifest: &SnapshotManifest,
        last_known_good_manifest: Option<&SnapshotManifest>,
        expected_schema: SnapshotSchemaVersion,
    ) -> SnapshotRecoverySelection {
        match self.load_current_snapshot_segments(current_manifest, expected_schema) {
            Ok(snapshot) => SnapshotRecoverySelection::UseCurrent(snapshot),
            Err(current_error) => {
                if let Some(last_known_good_manifest) = last_known_good_manifest {
                    match self.load_last_known_good_snapshot_segments(
                        last_known_good_manifest,
                        expected_schema,
                    ) {
                        Ok(snapshot) => SnapshotRecoverySelection::UseLastKnownGood {
                            snapshot,
                            current_error: Box::new(current_error),
                        },
                        Err(last_known_good_error) => SnapshotRecoverySelection::Rebuild {
                            current_error: Box::new(current_error),
                            last_known_good_error: Some(Box::new(last_known_good_error)),
                        },
                    }
                } else {
                    SnapshotRecoverySelection::Rebuild {
                        current_error: Box::new(current_error),
                        last_known_good_error: None,
                    }
                }
            }
        }
    }

    fn update_log_path(&self) -> PathBuf {
        self.root.join("wal").join("update-log.ffwal")
    }

    fn checkpoint_file_path(&self) -> PathBuf {
        self.root.join("checkpoints").join("current.ffchk")
    }

    fn checkpoint_file_temp_path(
        &self,
        checkpoints_dir: &Path,
        checkpoint_generation: SnapshotGeneration,
    ) -> PathBuf {
        let id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
        checkpoints_dir.join(format!(
            ".current-checkpoint-{}-{}-{id}",
            checkpoint_generation.get(),
            std::process::id()
        ))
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

    fn dirty_volume_file_path(&self) -> PathBuf {
        self.root.join("state").join("dirty-volume.ffdirty")
    }

    fn dirty_volume_file_temp_path(&self, state_dir: &Path) -> PathBuf {
        let id = NEXT_STAGING_ID.fetch_add(1, Ordering::Relaxed);
        state_dir.join(format!(".dirty-volume-{}-{id}", std::process::id()))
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

/// Summary of entries appended to the update-log WAL file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UpdateLogAppend {
    path: PathBuf,
    entries_appended: usize,
    first_sequence: Option<UpdateSequenceNumber>,
    last_sequence: Option<UpdateSequenceNumber>,
}

impl UpdateLogAppend {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub const fn entries_appended(&self) -> usize {
        self.entries_appended
    }

    #[must_use]
    pub const fn first_sequence(&self) -> Option<UpdateSequenceNumber> {
        self.first_sequence
    }

    #[must_use]
    pub const fn last_sequence(&self) -> Option<UpdateSequenceNumber> {
        self.last_sequence
    }
}

/// Checkpoint metadata published to the current checkpoint file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedCheckpointFile {
    path: PathBuf,
    checkpoint_generation: SnapshotGeneration,
    durable_snapshot_generation: SnapshotGeneration,
    journal_checkpoints: Vec<JournalCheckpoint>,
}

impl PublishedCheckpointFile {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub const fn checkpoint_generation(&self) -> SnapshotGeneration {
        self.checkpoint_generation
    }

    #[must_use]
    pub const fn durable_snapshot_generation(&self) -> SnapshotGeneration {
        self.durable_snapshot_generation
    }

    #[must_use]
    pub fn journal_checkpoints(&self) -> &[JournalCheckpoint] {
        &self.journal_checkpoints
    }
}

/// Result of publishing a journal replay through the durable current snapshot path.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedReplaySnapshotGeneration {
    snapshot_generation: PublishedSnapshotGeneration,
    checkpoint_file: PublishedCheckpointFile,
    replay_result: JournalReplayApplyResult,
}

impl PublishedReplaySnapshotGeneration {
    #[must_use]
    pub const fn snapshot_generation(&self) -> &PublishedSnapshotGeneration {
        &self.snapshot_generation
    }

    #[must_use]
    pub const fn checkpoint_file(&self) -> &PublishedCheckpointFile {
        &self.checkpoint_file
    }

    #[must_use]
    pub const fn replay_result(&self) -> &JournalReplayApplyResult {
        &self.replay_result
    }
}

/// Checkpoint metadata loaded from the current checkpoint file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadedCheckpointFile {
    path: PathBuf,
    checkpoint_generation: SnapshotGeneration,
    durable_snapshot_generation: SnapshotGeneration,
    journal_checkpoints: Vec<JournalCheckpoint>,
}

impl LoadedCheckpointFile {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub const fn checkpoint_generation(&self) -> SnapshotGeneration {
        self.checkpoint_generation
    }

    #[must_use]
    pub const fn durable_snapshot_generation(&self) -> SnapshotGeneration {
        self.durable_snapshot_generation
    }

    #[must_use]
    pub fn journal_checkpoints(&self) -> &[JournalCheckpoint] {
        &self.journal_checkpoints
    }
}

/// Dirty-volume state published to the local state file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PublishedDirtyVolumeState {
    path: PathBuf,
    state: DirtyVolumeState,
}

impl PublishedDirtyVolumeState {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub const fn state(&self) -> &DirtyVolumeState {
        &self.state
    }
}

/// Dirty-volume state loaded from the local state file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LoadedDirtyVolumeState {
    path: PathBuf,
    state: DirtyVolumeState,
}

impl LoadedDirtyVolumeState {
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    #[must_use]
    pub const fn state(&self) -> &DirtyVolumeState {
        &self.state
    }
}

/// Read-only recovery inputs observed from the current persistence files.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservedRecoveryInputs {
    current_snapshot: LoadedSnapshotSegments,
    checkpoint_file: Option<LoadedCheckpointFile>,
    update_log_entries: Vec<UpdateLogEntry>,
    replay_plan: UpdateLogReplayPlan,
}

impl ObservedRecoveryInputs {
    #[must_use]
    pub const fn current_snapshot(&self) -> &LoadedSnapshotSegments {
        &self.current_snapshot
    }

    #[must_use]
    pub const fn checkpoint_file(&self) -> Option<&LoadedCheckpointFile> {
        self.checkpoint_file.as_ref()
    }

    #[must_use]
    pub fn update_log_entries(&self) -> &[UpdateLogEntry] {
        &self.update_log_entries
    }

    #[must_use]
    pub const fn replay_plan(&self) -> UpdateLogReplayPlan {
        self.replay_plan
    }
}

/// Read-only snapshot candidate selected during recovery.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SnapshotRecoverySelection {
    UseCurrent(LoadedSnapshotSegments),
    UseLastKnownGood {
        snapshot: LoadedSnapshotSegments,
        current_error: Box<SnapshotStoreError>,
    },
    Rebuild {
        current_error: Box<SnapshotStoreError>,
        last_known_good_error: Option<Box<SnapshotStoreError>>,
    },
}

/// Filesystem snapshot publishing failures.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SnapshotStoreError {
    ManifestSegments(SnapshotManifestSegmentValidationError),
    SnapshotSegmentSetDecode(SnapshotSegmentSetDecodeError),
    SnapshotSegmentSetEncode(SnapshotSegmentSetEncodeError),
    JournalReplay(JournalReplayError),
    UpdateLogValidation(UpdateLogValidationError),
    UpdateLogDecode(UpdateLogDecodeError),
    CheckpointFileDecode(CheckpointFileDecodeError),
    DirtyVolumeFileDecode(DirtyVolumeFileDecodeError),
    CheckpointAfterDurableSnapshot {
        checkpoint: SnapshotGeneration,
        durable_snapshot: SnapshotGeneration,
    },
    CheckpointDurableSnapshotMismatch {
        current: SnapshotGeneration,
        checkpoint_durable: SnapshotGeneration,
    },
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
    CreateUpdateLogDirectory,
    ReadUpdateLog,
    OpenUpdateLogAppend,
    WriteUpdateLog,
    CreateCheckpointDirectory,
    WriteCheckpointFile,
    ReplaceCheckpointFile,
    ReadCheckpointFile,
    CreateDirtyVolumeDirectory,
    WriteDirtyVolumeFile,
    ReplaceDirtyVolumeFile,
    ReadDirtyVolumeFile,
}

/// Strict parser failures for project-owned update-log WAL records.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UpdateLogDecodeError {
    RecordHeaderTooShort {
        offset: usize,
        expected: usize,
        actual: usize,
    },
    UnsupportedMagic {
        offset: usize,
        actual: [u8; 8],
    },
    UnsupportedVersion {
        offset: usize,
        version: u16,
    },
    PayloadLengthTooLarge {
        offset: usize,
        length: u64,
    },
    TruncatedPayload {
        offset: usize,
        expected: u64,
        actual: usize,
    },
    ChecksumMismatch {
        offset: usize,
        expected: SegmentPayloadChecksum,
        actual: SegmentPayloadChecksum,
    },
    PayloadTooShort {
        offset: usize,
        field: &'static str,
        expected: usize,
        actual: usize,
    },
    UnknownEntryKind {
        offset: usize,
        tag: u8,
    },
    InvalidIdentityPresence {
        offset: usize,
        tag: u8,
    },
    MissingItemIdentity {
        offset: usize,
        class: UpdateLogEntryClass,
    },
    UnexpectedItemIdentity {
        offset: usize,
        class: UpdateLogEntryClass,
    },
    UnknownFileKeyTag {
        offset: usize,
        tag: u8,
    },
    InvalidParentPresence {
        offset: usize,
        tag: u8,
    },
    InvalidUtf8 {
        offset: usize,
        field: &'static str,
    },
    TrailingPayloadBytes {
        offset: usize,
        expected_end: usize,
        actual_len: usize,
    },
    InvalidSequence(UpdateLogValidationError),
}

/// Strict parser failures for the project-owned checkpoint file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CheckpointFileDecodeError {
    HeaderTooShort {
        expected: usize,
        actual: usize,
    },
    UnsupportedMagic {
        actual: [u8; 8],
    },
    UnsupportedVersion {
        version: u16,
    },
    PayloadLengthTooLarge {
        length: u64,
    },
    TruncatedPayload {
        expected: u64,
        actual: usize,
    },
    ChecksumMismatch {
        expected: SegmentPayloadChecksum,
        actual: SegmentPayloadChecksum,
    },
    PayloadTooShort {
        field: &'static str,
        expected: usize,
        actual: usize,
    },
    InvalidUtf8 {
        field: &'static str,
    },
    TrailingPayloadBytes {
        expected_end: usize,
        actual_len: usize,
    },
}

/// Strict parser failures for the project-owned dirty-volume file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DirtyVolumeFileDecodeError {
    HeaderTooShort {
        expected: usize,
        actual: usize,
    },
    UnsupportedMagic {
        actual: [u8; 8],
    },
    UnsupportedVersion {
        version: u16,
    },
    PayloadLengthTooLarge {
        length: u64,
    },
    TruncatedPayload {
        expected: u64,
        actual: usize,
    },
    ChecksumMismatch {
        expected: SegmentPayloadChecksum,
        actual: SegmentPayloadChecksum,
    },
    PayloadTooShort {
        field: &'static str,
        expected: usize,
        actual: usize,
    },
    InvalidUtf8 {
        field: &'static str,
    },
    UnknownReasonTag {
        tag: u8,
    },
    InvalidCheckpointPresence {
        tag: u8,
    },
    TrailingPayloadBytes {
        expected_end: usize,
        actual_len: usize,
    },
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

const UPDATE_LOG_RECORD_MAGIC: [u8; 8] = *b"FFWAL001";
const UPDATE_LOG_RECORD_VERSION: u16 = 1;
const UPDATE_LOG_RECORD_HEADER_LEN: usize = 8 + 2 + 8 + 8;
const CHECKPOINT_FILE_MAGIC: [u8; 8] = *b"FFCHK001";
const CHECKPOINT_FILE_VERSION: u16 = 1;
const CHECKPOINT_FILE_HEADER_LEN: usize = 8 + 2 + 8 + 8;
const DIRTY_VOLUME_FILE_MAGIC: [u8; 8] = *b"FFDVT001";
const DIRTY_VOLUME_FILE_VERSION: u16 = 1;
const DIRTY_VOLUME_FILE_HEADER_LEN: usize = 8 + 2 + 8 + 8;

const UPDATE_LOG_KIND_UPSERT: u8 = 1;
const UPDATE_LOG_KIND_TOMBSTONE: u8 = 2;
const UPDATE_LOG_KIND_RENAME: u8 = 3;
const UPDATE_LOG_KIND_CHECKPOINT_BOUNDARY: u8 = 4;

const DIRTY_VOLUME_REASON_UNTRUSTED_CHECKPOINT: u8 = 1;
const DIRTY_VOLUME_REASON_REBUILD_REQUIRED: u8 = 2;

const FILE_KEY_TAG_NTFS64: u8 = 1;
const FILE_KEY_TAG_REFS128: u8 = 2;
const FILE_KEY_TAG_FILE_ID_128: u8 = 3;

#[derive(Clone, Debug, Eq, PartialEq)]
struct DecodedCheckpointFile {
    checkpoint_generation: SnapshotGeneration,
    durable_snapshot_generation: SnapshotGeneration,
    journal_checkpoints: Vec<JournalCheckpoint>,
}

fn encode_checkpoint_file(
    checkpoint_generation: SnapshotGeneration,
    durable_snapshot_generation: SnapshotGeneration,
    journal_checkpoints: &[JournalCheckpoint],
) -> Vec<u8> {
    let payload = encode_checkpoint_payload(
        checkpoint_generation,
        durable_snapshot_generation,
        journal_checkpoints,
    );
    let checksum = SegmentPayloadChecksum::from_bytes(&payload);
    let mut bytes = Vec::with_capacity(CHECKPOINT_FILE_HEADER_LEN + payload.len());
    bytes.extend_from_slice(&CHECKPOINT_FILE_MAGIC);
    bytes.extend_from_slice(&CHECKPOINT_FILE_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    bytes.extend_from_slice(&checksum.get().to_le_bytes());
    bytes.extend_from_slice(&payload);
    bytes
}

fn encode_checkpoint_payload(
    checkpoint_generation: SnapshotGeneration,
    durable_snapshot_generation: SnapshotGeneration,
    journal_checkpoints: &[JournalCheckpoint],
) -> Vec<u8> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&checkpoint_generation.get().to_le_bytes());
    payload.extend_from_slice(&durable_snapshot_generation.get().to_le_bytes());
    payload.extend_from_slice(&(journal_checkpoints.len() as u32).to_le_bytes());
    for checkpoint in journal_checkpoints {
        encode_string(&mut payload, checkpoint.volume_key().as_str());
        payload.extend_from_slice(&checkpoint.journal_id().to_le_bytes());
        payload.extend_from_slice(&checkpoint.next_usn().to_le_bytes());
    }
    payload
}

fn decode_checkpoint_file(
    bytes: &[u8],
) -> Result<DecodedCheckpointFile, CheckpointFileDecodeError> {
    if bytes.len() < CHECKPOINT_FILE_HEADER_LEN {
        return Err(CheckpointFileDecodeError::HeaderTooShort {
            expected: CHECKPOINT_FILE_HEADER_LEN,
            actual: bytes.len(),
        });
    }

    let mut magic = [0_u8; 8];
    magic.copy_from_slice(&bytes[0..8]);
    if magic != CHECKPOINT_FILE_MAGIC {
        return Err(CheckpointFileDecodeError::UnsupportedMagic { actual: magic });
    }

    let version = u16::from_le_bytes(bytes[8..10].try_into().expect("fixed header range"));
    if version != CHECKPOINT_FILE_VERSION {
        return Err(CheckpointFileDecodeError::UnsupportedVersion { version });
    }

    let payload_len = u64::from_le_bytes(bytes[10..18].try_into().expect("fixed header range"));
    let checksum = u64::from_le_bytes(bytes[18..26].try_into().expect("fixed header range"));
    let payload_len_usize = usize::try_from(payload_len).map_err(|_| {
        CheckpointFileDecodeError::PayloadLengthTooLarge {
            length: payload_len,
        }
    })?;
    let payload_start = CHECKPOINT_FILE_HEADER_LEN;
    let payload_end = payload_start.checked_add(payload_len_usize).ok_or(
        CheckpointFileDecodeError::PayloadLengthTooLarge {
            length: payload_len,
        },
    )?;
    if payload_end > bytes.len() {
        return Err(CheckpointFileDecodeError::TruncatedPayload {
            expected: payload_len,
            actual: bytes.len() - payload_start,
        });
    }
    if payload_end != bytes.len() {
        return Err(CheckpointFileDecodeError::TrailingPayloadBytes {
            expected_end: payload_end,
            actual_len: bytes.len(),
        });
    }

    let payload = &bytes[payload_start..payload_end];
    let expected = SegmentPayloadChecksum::new(checksum);
    let actual = SegmentPayloadChecksum::from_bytes(payload);
    if expected != actual {
        return Err(CheckpointFileDecodeError::ChecksumMismatch { expected, actual });
    }

    decode_checkpoint_payload(payload)
}

fn decode_checkpoint_payload(
    payload: &[u8],
) -> Result<DecodedCheckpointFile, CheckpointFileDecodeError> {
    let mut reader = CheckpointFilePayloadReader::new(payload);
    let checkpoint_generation = SnapshotGeneration::new(reader.read_u64("checkpoint_generation")?);
    let durable_snapshot_generation =
        SnapshotGeneration::new(reader.read_u64("durable_snapshot_generation")?);
    let count = reader.read_u32("journal_checkpoint_count")?;
    let mut journal_checkpoints = Vec::new();
    for _ in 0..count {
        let volume_key = reader.read_string("journal_checkpoint.volume_key")?;
        let journal_id = reader.read_u64("journal_checkpoint.journal_id")?;
        let next_usn = reader.read_i64("journal_checkpoint.next_usn")?;
        journal_checkpoints.push(JournalCheckpoint::new(
            VolumeKey::new(volume_key),
            journal_id,
            next_usn,
        ));
    }
    reader.finish()?;

    Ok(DecodedCheckpointFile {
        checkpoint_generation,
        durable_snapshot_generation,
        journal_checkpoints,
    })
}

fn encode_dirty_volume_file(state: &DirtyVolumeState) -> Vec<u8> {
    let payload = encode_dirty_volume_payload(state);
    let checksum = SegmentPayloadChecksum::from_bytes(&payload);
    let mut bytes = Vec::with_capacity(DIRTY_VOLUME_FILE_HEADER_LEN + payload.len());
    bytes.extend_from_slice(&DIRTY_VOLUME_FILE_MAGIC);
    bytes.extend_from_slice(&DIRTY_VOLUME_FILE_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    bytes.extend_from_slice(&checksum.get().to_le_bytes());
    bytes.extend_from_slice(&payload);
    bytes
}

fn encode_dirty_volume_payload(state: &DirtyVolumeState) -> Vec<u8> {
    let mut payload = Vec::new();
    encode_string(&mut payload, state.volume_key().as_str());
    payload.push(match state.reason() {
        DirtyVolumeReason::UntrustedCheckpoint => DIRTY_VOLUME_REASON_UNTRUSTED_CHECKPOINT,
        DirtyVolumeReason::RebuildRequired => DIRTY_VOLUME_REASON_REBUILD_REQUIRED,
    });
    match state.last_checkpoint() {
        Some(checkpoint) => {
            payload.push(1);
            encode_string(&mut payload, checkpoint.volume_key().as_str());
            payload.extend_from_slice(&checkpoint.journal_id().to_le_bytes());
            payload.extend_from_slice(&checkpoint.next_usn().to_le_bytes());
        }
        None => payload.push(0),
    }
    payload
}

fn decode_dirty_volume_file(bytes: &[u8]) -> Result<DirtyVolumeState, DirtyVolumeFileDecodeError> {
    if bytes.len() < DIRTY_VOLUME_FILE_HEADER_LEN {
        return Err(DirtyVolumeFileDecodeError::HeaderTooShort {
            expected: DIRTY_VOLUME_FILE_HEADER_LEN,
            actual: bytes.len(),
        });
    }

    let mut magic = [0_u8; 8];
    magic.copy_from_slice(&bytes[0..8]);
    if magic != DIRTY_VOLUME_FILE_MAGIC {
        return Err(DirtyVolumeFileDecodeError::UnsupportedMagic { actual: magic });
    }

    let version = u16::from_le_bytes(bytes[8..10].try_into().expect("fixed header range"));
    if version != DIRTY_VOLUME_FILE_VERSION {
        return Err(DirtyVolumeFileDecodeError::UnsupportedVersion { version });
    }

    let payload_len = u64::from_le_bytes(bytes[10..18].try_into().expect("fixed header range"));
    let checksum = u64::from_le_bytes(bytes[18..26].try_into().expect("fixed header range"));
    let payload_len_usize = usize::try_from(payload_len).map_err(|_| {
        DirtyVolumeFileDecodeError::PayloadLengthTooLarge {
            length: payload_len,
        }
    })?;
    let payload_start = DIRTY_VOLUME_FILE_HEADER_LEN;
    let payload_end = payload_start.checked_add(payload_len_usize).ok_or(
        DirtyVolumeFileDecodeError::PayloadLengthTooLarge {
            length: payload_len,
        },
    )?;
    if payload_end > bytes.len() {
        return Err(DirtyVolumeFileDecodeError::TruncatedPayload {
            expected: payload_len,
            actual: bytes.len() - payload_start,
        });
    }
    if payload_end != bytes.len() {
        return Err(DirtyVolumeFileDecodeError::TrailingPayloadBytes {
            expected_end: payload_end,
            actual_len: bytes.len(),
        });
    }

    let payload = &bytes[payload_start..payload_end];
    let expected = SegmentPayloadChecksum::new(checksum);
    let actual = SegmentPayloadChecksum::from_bytes(payload);
    if expected != actual {
        return Err(DirtyVolumeFileDecodeError::ChecksumMismatch { expected, actual });
    }

    decode_dirty_volume_payload(payload)
}

fn decode_dirty_volume_payload(
    payload: &[u8],
) -> Result<DirtyVolumeState, DirtyVolumeFileDecodeError> {
    let mut reader = DirtyVolumeFilePayloadReader::new(payload);
    let volume_key = reader.read_string("volume_key")?;
    let reason = match reader.read_u8("reason")? {
        DIRTY_VOLUME_REASON_UNTRUSTED_CHECKPOINT => DirtyVolumeReason::UntrustedCheckpoint,
        DIRTY_VOLUME_REASON_REBUILD_REQUIRED => DirtyVolumeReason::RebuildRequired,
        tag => return Err(DirtyVolumeFileDecodeError::UnknownReasonTag { tag }),
    };
    let last_checkpoint = match reader.read_u8("checkpoint_presence")? {
        0 => None,
        1 => {
            let checkpoint_volume_key = reader.read_string("checkpoint.volume_key")?;
            let journal_id = reader.read_u64("checkpoint.journal_id")?;
            let next_usn = reader.read_i64("checkpoint.next_usn")?;
            Some(JournalCheckpoint::new(
                VolumeKey::new(checkpoint_volume_key),
                journal_id,
                next_usn,
            ))
        }
        tag => return Err(DirtyVolumeFileDecodeError::InvalidCheckpointPresence { tag }),
    };
    reader.finish()?;

    Ok(DirtyVolumeState::new(
        VolumeKey::new(volume_key),
        reason,
        last_checkpoint,
    ))
}

fn encode_update_log_record(entry: &UpdateLogEntry) -> Result<Vec<u8>, SnapshotStoreError> {
    let payload = encode_update_log_payload(entry)?;
    let checksum = SegmentPayloadChecksum::from_bytes(&payload);
    let mut bytes = Vec::with_capacity(UPDATE_LOG_RECORD_HEADER_LEN + payload.len());
    bytes.extend_from_slice(&UPDATE_LOG_RECORD_MAGIC);
    bytes.extend_from_slice(&UPDATE_LOG_RECORD_VERSION.to_le_bytes());
    bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
    bytes.extend_from_slice(&checksum.get().to_le_bytes());
    bytes.extend_from_slice(&payload);
    Ok(bytes)
}

fn encode_update_log_payload(entry: &UpdateLogEntry) -> Result<Vec<u8>, SnapshotStoreError> {
    let mut payload = Vec::new();
    payload.extend_from_slice(&entry.sequence().get().to_le_bytes());
    payload.extend_from_slice(&entry.snapshot_generation().get().to_le_bytes());

    match entry.kind() {
        UpdateLogEntryKind::Upsert => {
            payload.push(UPDATE_LOG_KIND_UPSERT);
            encode_item_identity(&mut payload, entry, UpdateLogEntryClass::Upsert)?;
        }
        UpdateLogEntryKind::Tombstone => {
            payload.push(UPDATE_LOG_KIND_TOMBSTONE);
            encode_item_identity(&mut payload, entry, UpdateLogEntryClass::Tombstone)?;
        }
        UpdateLogEntryKind::Rename {
            new_parent_file_key,
            new_name,
        } => {
            payload.push(UPDATE_LOG_KIND_RENAME);
            encode_item_identity(&mut payload, entry, UpdateLogEntryClass::Rename)?;
            encode_optional_file_key(&mut payload, *new_parent_file_key);
            encode_string(&mut payload, new_name);
        }
        UpdateLogEntryKind::CheckpointBoundary { checkpoint } => {
            payload.push(UPDATE_LOG_KIND_CHECKPOINT_BOUNDARY);
            payload.push(0);
            encode_string(&mut payload, checkpoint.volume_key().as_str());
            payload.extend_from_slice(&checkpoint.journal_id().to_le_bytes());
            payload.extend_from_slice(&checkpoint.next_usn().to_le_bytes());
        }
    }

    Ok(payload)
}

fn encode_item_identity(
    payload: &mut Vec<u8>,
    entry: &UpdateLogEntry,
    class: UpdateLogEntryClass,
) -> Result<(), SnapshotStoreError> {
    let identity = entry
        .item_identity()
        .ok_or(SnapshotStoreError::UpdateLogDecode(
            UpdateLogDecodeError::MissingItemIdentity { offset: 0, class },
        ))?;
    payload.push(1);
    payload.extend_from_slice(&identity.volume_id().get().to_le_bytes());
    encode_file_key(payload, identity.file_key());
    Ok(())
}

fn encode_optional_file_key(payload: &mut Vec<u8>, file_key: Option<FileKey>) {
    match file_key {
        Some(file_key) => {
            payload.push(1);
            encode_file_key(payload, file_key);
        }
        None => payload.push(0),
    }
}

fn encode_file_key(payload: &mut Vec<u8>, file_key: FileKey) {
    match file_key {
        FileKey::Ntfs64(value) => {
            payload.push(FILE_KEY_TAG_NTFS64);
            payload.extend_from_slice(&value.to_le_bytes());
        }
        FileKey::Refs128(value) => {
            payload.push(FILE_KEY_TAG_REFS128);
            payload.extend_from_slice(&value.to_le_bytes());
        }
        FileKey::FileId128(value) => {
            payload.push(FILE_KEY_TAG_FILE_ID_128);
            payload.extend_from_slice(&value);
        }
    }
}

fn encode_string(payload: &mut Vec<u8>, value: &str) {
    payload.extend_from_slice(&(value.len() as u32).to_le_bytes());
    payload.extend_from_slice(value.as_bytes());
}

fn decode_update_log_records(bytes: &[u8]) -> Result<Vec<UpdateLogEntry>, UpdateLogDecodeError> {
    let mut entries = Vec::new();
    let mut offset = 0;

    while offset < bytes.len() {
        let remaining = bytes.len() - offset;
        if remaining < UPDATE_LOG_RECORD_HEADER_LEN {
            return Err(UpdateLogDecodeError::RecordHeaderTooShort {
                offset,
                expected: UPDATE_LOG_RECORD_HEADER_LEN,
                actual: remaining,
            });
        }

        let mut magic = [0_u8; 8];
        magic.copy_from_slice(&bytes[offset..offset + 8]);
        if magic != UPDATE_LOG_RECORD_MAGIC {
            return Err(UpdateLogDecodeError::UnsupportedMagic {
                offset,
                actual: magic,
            });
        }

        let version = u16::from_le_bytes(
            bytes[offset + 8..offset + 10]
                .try_into()
                .expect("fixed WAL header range"),
        );
        if version != UPDATE_LOG_RECORD_VERSION {
            return Err(UpdateLogDecodeError::UnsupportedVersion { offset, version });
        }

        let payload_len = u64::from_le_bytes(
            bytes[offset + 10..offset + 18]
                .try_into()
                .expect("fixed WAL header range"),
        );
        let checksum = u64::from_le_bytes(
            bytes[offset + 18..offset + 26]
                .try_into()
                .expect("fixed WAL header range"),
        );
        let payload_len_usize = usize::try_from(payload_len).map_err(|_| {
            UpdateLogDecodeError::PayloadLengthTooLarge {
                offset,
                length: payload_len,
            }
        })?;
        let payload_start = offset + UPDATE_LOG_RECORD_HEADER_LEN;
        let payload_end = payload_start.checked_add(payload_len_usize).ok_or(
            UpdateLogDecodeError::PayloadLengthTooLarge {
                offset,
                length: payload_len,
            },
        )?;
        if payload_end > bytes.len() {
            return Err(UpdateLogDecodeError::TruncatedPayload {
                offset,
                expected: payload_len,
                actual: bytes.len() - payload_start,
            });
        }

        let payload = &bytes[payload_start..payload_end];
        let expected = SegmentPayloadChecksum::new(checksum);
        let actual = SegmentPayloadChecksum::from_bytes(payload);
        if expected != actual {
            return Err(UpdateLogDecodeError::ChecksumMismatch {
                offset,
                expected,
                actual,
            });
        }

        entries.push(decode_update_log_payload(offset, payload)?);
        offset = payload_end;
    }

    validate_update_log_entries(&entries).map_err(UpdateLogDecodeError::InvalidSequence)?;

    Ok(entries)
}

fn decode_update_log_payload(
    offset: usize,
    payload: &[u8],
) -> Result<UpdateLogEntry, UpdateLogDecodeError> {
    let mut reader = UpdateLogPayloadReader::new(offset, payload);
    let sequence = UpdateSequenceNumber::new(reader.read_u64("sequence")?);
    let snapshot_generation = SnapshotGeneration::new(reader.read_u64("snapshot_generation")?);
    let kind_tag = reader.read_u8("kind")?;
    let item_identity = reader.read_optional_identity()?;

    let entry = match kind_tag {
        UPDATE_LOG_KIND_UPSERT => {
            let identity =
                require_item_identity(offset, UpdateLogEntryClass::Upsert, item_identity)?;
            UpdateLogEntry::upsert(sequence, snapshot_generation, identity)
        }
        UPDATE_LOG_KIND_TOMBSTONE => {
            let identity =
                require_item_identity(offset, UpdateLogEntryClass::Tombstone, item_identity)?;
            UpdateLogEntry::tombstone(sequence, snapshot_generation, identity)
        }
        UPDATE_LOG_KIND_RENAME => {
            let identity =
                require_item_identity(offset, UpdateLogEntryClass::Rename, item_identity)?;
            let new_parent_file_key = reader.read_optional_file_key("rename.parent_presence")?;
            let new_name = reader.read_string("rename.new_name")?;
            UpdateLogEntry::rename(
                sequence,
                snapshot_generation,
                identity,
                new_parent_file_key,
                new_name,
            )
        }
        UPDATE_LOG_KIND_CHECKPOINT_BOUNDARY => {
            if item_identity.is_some() {
                return Err(UpdateLogDecodeError::UnexpectedItemIdentity {
                    offset,
                    class: UpdateLogEntryClass::CheckpointBoundary,
                });
            }
            let volume_key = reader.read_string("checkpoint.volume_key")?;
            let journal_id = reader.read_u64("checkpoint.journal_id")?;
            let next_usn = reader.read_i64("checkpoint.next_usn")?;
            UpdateLogEntry::checkpoint_boundary(
                sequence,
                snapshot_generation,
                JournalCheckpoint::new(VolumeKey::new(volume_key), journal_id, next_usn),
            )
        }
        tag => return Err(UpdateLogDecodeError::UnknownEntryKind { offset, tag }),
    };

    reader.finish()?;
    Ok(entry)
}

fn require_item_identity(
    offset: usize,
    class: UpdateLogEntryClass,
    identity: Option<FileIdentity>,
) -> Result<FileIdentity, UpdateLogDecodeError> {
    identity.ok_or(UpdateLogDecodeError::MissingItemIdentity { offset, class })
}

struct CheckpointFilePayloadReader<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

struct DirtyVolumeFilePayloadReader<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

impl<'a> DirtyVolumeFilePayloadReader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, cursor: 0 }
    }

    fn finish(self) -> Result<(), DirtyVolumeFileDecodeError> {
        if self.cursor == self.bytes.len() {
            Ok(())
        } else {
            Err(DirtyVolumeFileDecodeError::TrailingPayloadBytes {
                expected_end: self.cursor,
                actual_len: self.bytes.len(),
            })
        }
    }

    fn read_u8(&mut self, field: &'static str) -> Result<u8, DirtyVolumeFileDecodeError> {
        Ok(self.read_exact(field, 1)?[0])
    }

    fn read_u32(&mut self, field: &'static str) -> Result<u32, DirtyVolumeFileDecodeError> {
        Ok(u32::from_le_bytes(
            self.read_exact(field, 4)?
                .try_into()
                .expect("fixed u32 field length"),
        ))
    }

    fn read_u64(&mut self, field: &'static str) -> Result<u64, DirtyVolumeFileDecodeError> {
        Ok(u64::from_le_bytes(
            self.read_exact(field, 8)?
                .try_into()
                .expect("fixed u64 field length"),
        ))
    }

    fn read_i64(&mut self, field: &'static str) -> Result<i64, DirtyVolumeFileDecodeError> {
        Ok(i64::from_le_bytes(
            self.read_exact(field, 8)?
                .try_into()
                .expect("fixed i64 field length"),
        ))
    }

    fn read_string(&mut self, field: &'static str) -> Result<String, DirtyVolumeFileDecodeError> {
        let len = self.read_u32(field)? as usize;
        let bytes = self.read_exact(field, len)?;
        String::from_utf8(bytes.to_vec())
            .map_err(|_| DirtyVolumeFileDecodeError::InvalidUtf8 { field })
    }

    fn read_exact(
        &mut self,
        field: &'static str,
        len: usize,
    ) -> Result<&'a [u8], DirtyVolumeFileDecodeError> {
        let end =
            self.cursor
                .checked_add(len)
                .ok_or(DirtyVolumeFileDecodeError::PayloadTooShort {
                    field,
                    expected: len,
                    actual: self.bytes.len().saturating_sub(self.cursor),
                })?;
        if end > self.bytes.len() {
            return Err(DirtyVolumeFileDecodeError::PayloadTooShort {
                field,
                expected: len,
                actual: self.bytes.len().saturating_sub(self.cursor),
            });
        }
        let bytes = &self.bytes[self.cursor..end];
        self.cursor = end;
        Ok(bytes)
    }
}

impl<'a> CheckpointFilePayloadReader<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, cursor: 0 }
    }

    fn finish(self) -> Result<(), CheckpointFileDecodeError> {
        if self.cursor == self.bytes.len() {
            Ok(())
        } else {
            Err(CheckpointFileDecodeError::TrailingPayloadBytes {
                expected_end: self.cursor,
                actual_len: self.bytes.len(),
            })
        }
    }

    fn read_u32(&mut self, field: &'static str) -> Result<u32, CheckpointFileDecodeError> {
        Ok(u32::from_le_bytes(
            self.read_exact(field, 4)?
                .try_into()
                .expect("fixed u32 field length"),
        ))
    }

    fn read_u64(&mut self, field: &'static str) -> Result<u64, CheckpointFileDecodeError> {
        Ok(u64::from_le_bytes(
            self.read_exact(field, 8)?
                .try_into()
                .expect("fixed u64 field length"),
        ))
    }

    fn read_i64(&mut self, field: &'static str) -> Result<i64, CheckpointFileDecodeError> {
        Ok(i64::from_le_bytes(
            self.read_exact(field, 8)?
                .try_into()
                .expect("fixed i64 field length"),
        ))
    }

    fn read_string(&mut self, field: &'static str) -> Result<String, CheckpointFileDecodeError> {
        let len = self.read_u32(field)? as usize;
        let bytes = self.read_exact(field, len)?;
        String::from_utf8(bytes.to_vec())
            .map_err(|_| CheckpointFileDecodeError::InvalidUtf8 { field })
    }

    fn read_exact(
        &mut self,
        field: &'static str,
        len: usize,
    ) -> Result<&'a [u8], CheckpointFileDecodeError> {
        let end =
            self.cursor
                .checked_add(len)
                .ok_or(CheckpointFileDecodeError::PayloadTooShort {
                    field,
                    expected: len,
                    actual: self.bytes.len().saturating_sub(self.cursor),
                })?;
        if end > self.bytes.len() {
            return Err(CheckpointFileDecodeError::PayloadTooShort {
                field,
                expected: len,
                actual: self.bytes.len().saturating_sub(self.cursor),
            });
        }
        let bytes = &self.bytes[self.cursor..end];
        self.cursor = end;
        Ok(bytes)
    }
}

struct UpdateLogPayloadReader<'a> {
    offset: usize,
    bytes: &'a [u8],
    cursor: usize,
}

impl<'a> UpdateLogPayloadReader<'a> {
    const fn new(offset: usize, bytes: &'a [u8]) -> Self {
        Self {
            offset,
            bytes,
            cursor: 0,
        }
    }

    fn finish(self) -> Result<(), UpdateLogDecodeError> {
        if self.cursor == self.bytes.len() {
            Ok(())
        } else {
            Err(UpdateLogDecodeError::TrailingPayloadBytes {
                offset: self.offset,
                expected_end: self.cursor,
                actual_len: self.bytes.len(),
            })
        }
    }

    fn read_u8(&mut self, field: &'static str) -> Result<u8, UpdateLogDecodeError> {
        Ok(self.read_exact(field, 1)?[0])
    }

    fn read_u32(&mut self, field: &'static str) -> Result<u32, UpdateLogDecodeError> {
        Ok(u32::from_le_bytes(
            self.read_exact(field, 4)?
                .try_into()
                .expect("fixed u32 field length"),
        ))
    }

    fn read_u64(&mut self, field: &'static str) -> Result<u64, UpdateLogDecodeError> {
        Ok(u64::from_le_bytes(
            self.read_exact(field, 8)?
                .try_into()
                .expect("fixed u64 field length"),
        ))
    }

    fn read_i64(&mut self, field: &'static str) -> Result<i64, UpdateLogDecodeError> {
        Ok(i64::from_le_bytes(
            self.read_exact(field, 8)?
                .try_into()
                .expect("fixed i64 field length"),
        ))
    }

    fn read_string(&mut self, field: &'static str) -> Result<String, UpdateLogDecodeError> {
        let len = self.read_u32(field)? as usize;
        let bytes = self.read_exact(field, len)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| UpdateLogDecodeError::InvalidUtf8 {
            offset: self.offset,
            field,
        })
    }

    fn read_optional_identity(&mut self) -> Result<Option<FileIdentity>, UpdateLogDecodeError> {
        match self.read_u8("identity_presence")? {
            0 => Ok(None),
            1 => {
                let volume_id = VolumeId::new(self.read_u32("identity.volume_id")?);
                let file_key = self.read_file_key("identity.file_key")?;
                Ok(Some(FileIdentity::new(volume_id, file_key)))
            }
            tag => Err(UpdateLogDecodeError::InvalidIdentityPresence {
                offset: self.offset,
                tag,
            }),
        }
    }

    fn read_optional_file_key(
        &mut self,
        field: &'static str,
    ) -> Result<Option<FileKey>, UpdateLogDecodeError> {
        match self.read_u8(field)? {
            0 => Ok(None),
            1 => Ok(Some(self.read_file_key(field)?)),
            tag => Err(UpdateLogDecodeError::InvalidParentPresence {
                offset: self.offset,
                tag,
            }),
        }
    }

    fn read_file_key(&mut self, field: &'static str) -> Result<FileKey, UpdateLogDecodeError> {
        match self.read_u8(field)? {
            FILE_KEY_TAG_NTFS64 => Ok(FileKey::Ntfs64(self.read_u64(field)?)),
            FILE_KEY_TAG_REFS128 => {
                let mut bytes = [0_u8; 16];
                bytes.copy_from_slice(self.read_exact(field, 16)?);
                Ok(FileKey::Refs128(u128::from_le_bytes(bytes)))
            }
            FILE_KEY_TAG_FILE_ID_128 => {
                let mut bytes = [0_u8; 16];
                bytes.copy_from_slice(self.read_exact(field, 16)?);
                Ok(FileKey::FileId128(bytes))
            }
            tag => Err(UpdateLogDecodeError::UnknownFileKeyTag {
                offset: self.offset,
                tag,
            }),
        }
    }

    fn read_exact(
        &mut self,
        field: &'static str,
        len: usize,
    ) -> Result<&'a [u8], UpdateLogDecodeError> {
        let end = self
            .cursor
            .checked_add(len)
            .ok_or(UpdateLogDecodeError::PayloadTooShort {
                offset: self.offset,
                field,
                expected: len,
                actual: self.bytes.len().saturating_sub(self.cursor),
            })?;
        if end > self.bytes.len() {
            return Err(UpdateLogDecodeError::PayloadTooShort {
                offset: self.offset,
                field,
                expected: len,
                actual: self.bytes.len().saturating_sub(self.cursor),
            });
        }
        let bytes = &self.bytes[self.cursor..end];
        self.cursor = end;
        Ok(bytes)
    }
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

fn loaded_segment_format_version(
    loaded: &LoadedSnapshotSegments,
) -> Result<SegmentFormatVersion, SnapshotStoreError> {
    let Some(first) = loaded.segments().first() else {
        return Err(SnapshotStoreError::SnapshotSegmentSetDecode(
            SnapshotSegmentSetDecodeError::MissingRequiredSegment(SnapshotSegmentKind::Items),
        ));
    };
    let first = decode_snapshot_segment_bytes(first.bytes()).map_err(|error| {
        SnapshotStoreError::SnapshotSegmentSetDecode(SnapshotSegmentSetDecodeError::SegmentBytes(
            error,
        ))
    })?;
    Ok(first.envelope().descriptor().format_version())
}

fn replay_manifest_from_loaded_segments(
    loaded: &LoadedSnapshotSegments,
    expected_schema: SnapshotSchemaVersion,
    target_generation: SnapshotGeneration,
    format_version: SegmentFormatVersion,
    checkpoint: JournalCheckpoint,
) -> SnapshotManifest {
    let segments = loaded
        .segments()
        .iter()
        .map(|segment| {
            SnapshotManifestSegment::new(
                SnapshotSegmentDescriptor::new(segment.kind(), target_generation, format_version),
                segment.logical_name(),
            )
        })
        .collect();
    SnapshotManifest::with_segments(
        expected_schema,
        target_generation,
        segments,
        vec![checkpoint],
    )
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

fn rename_checkpoint_file(
    temp_path: &Path,
    checkpoint_path: &Path,
) -> Result<(), SnapshotStoreError> {
    replace_generation_pointer(
        temp_path,
        checkpoint_path,
        SnapshotStoreIoOperation::ReplaceCheckpointFile,
    )
    .map_err(|error| SnapshotStoreError::Io {
        operation: SnapshotStoreIoOperation::ReplaceCheckpointFile,
        kind: error.kind(),
    })
}

fn rename_dirty_volume_file(
    temp_path: &Path,
    dirty_volume_path: &Path,
) -> Result<(), SnapshotStoreError> {
    replace_generation_pointer(
        temp_path,
        dirty_volume_path,
        SnapshotStoreIoOperation::ReplaceDirtyVolumeFile,
    )
    .map_err(|error| SnapshotStoreError::Io {
        operation: SnapshotStoreIoOperation::ReplaceDirtyVolumeFile,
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
        DirtyVolumeReason, DirtyVolumeState, FileIdentity, FileKey, ItemId, ItemKind,
        ItemLifecycle, ItemMetadata, ItemMetadataInput, ItemRecord, ItemTimestamps,
        JournalCheckpoint, JournalReplayApplyResult, JournalReplayBatch, JournalReplayCycleOutcome,
        JournalReplayRecord, NameTable, SegmentFormatVersion, SegmentPayloadChecksum,
        SnapshotGeneration, SnapshotManifest, SnapshotManifestSegment,
        SnapshotManifestSegmentValidationError, SnapshotSchemaVersion, SnapshotSegmentDescriptor,
        SnapshotSegmentKind, UpdateLogEntry, UpdateLogReplayPlan, UpdateLogValidationError,
        UpdateSequenceNumber, VolumeId, VolumeKey, VolumeRecord, VolumeTable,
        decode_snapshot_segment_set, encode_snapshot_segment_set,
    };

    use super::{
        CheckpointFileDecodeError, CurrentGenerationPointerParseError, DirtyVolumeFileDecodeError,
        SnapshotRecoverySelection, SnapshotStore, SnapshotStoreError, UpdateLogDecodeError,
    };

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
    fn publish_current_snapshot_generation_publishes_pointer_and_loads_back_exact_bytes() {
        let root = unique_test_root("publish_current_snapshot_generation_loads_back");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            45,
            [
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);

        let published = store
            .publish_current_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("current snapshot generation publishes");
        let loaded = store
            .load_current_snapshot_segments(&manifest, expected_schema)
            .expect("published current snapshot loads");

        assert_eq!(published.generation(), SnapshotGeneration::new(45));
        assert_eq!(
            published.path(),
            root.join("snapshots").join("generation-45").as_path()
        );
        assert_eq!(
            store
                .read_current_generation_pointer()
                .expect("current pointer reads"),
            SnapshotGeneration::new(45)
        );
        assert_eq!(loaded.generation(), SnapshotGeneration::new(45));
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
            assert_eq!(loaded_segment.bytes(), expected_bytes.as_slice());
        }

        remove_test_root(&root);
    }

    #[test]
    fn publish_current_snapshot_generation_validation_failure_keeps_existing_current_pointer() {
        let root = unique_test_root("publish_current_snapshot_generation_validation_failure");
        let expected_schema = SnapshotSchemaVersion::new(1);
        create_generation_dir(&root, 44);
        let store = SnapshotStore::new(&root);
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(44))
            .expect("existing current pointer publishes");
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            45,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );

        let err = store
            .publish_current_snapshot_generation(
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
        assert_eq!(
            store
                .read_current_generation_pointer()
                .expect("current pointer remains readable"),
            SnapshotGeneration::new(44)
        );
        assert!(!root.join("snapshots").join("generation-45").exists());
        assert_no_temp_pointer_files(&root);

        remove_test_root(&root);
    }

    #[test]
    fn publish_last_known_good_snapshot_generation_publishes_pointer_and_loads_back_exact_bytes() {
        let root = unique_test_root("publish_last_known_good_snapshot_generation_loads_back");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            46,
            [
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);

        let published = store
            .publish_last_known_good_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("last-known-good snapshot generation publishes");
        let loaded = store
            .load_last_known_good_snapshot_segments(&manifest, expected_schema)
            .expect("published LKG snapshot loads");

        assert_eq!(published.generation(), SnapshotGeneration::new(46));
        assert_eq!(
            published.path(),
            root.join("snapshots").join("generation-46").as_path()
        );
        assert_eq!(
            store
                .read_last_known_good_generation_pointer()
                .expect("LKG pointer reads"),
            SnapshotGeneration::new(46)
        );
        assert_eq!(loaded.generation(), SnapshotGeneration::new(46));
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
            assert_eq!(loaded_segment.bytes(), expected_bytes.as_slice());
        }

        remove_test_root(&root);
    }

    #[test]
    fn publish_last_known_good_snapshot_generation_validation_failure_keeps_existing_lkg_pointer() {
        let root =
            unique_test_root("publish_last_known_good_snapshot_generation_validation_failure");
        let expected_schema = SnapshotSchemaVersion::new(1);
        create_generation_dir(&root, 45);
        let store = SnapshotStore::new(&root);
        store
            .publish_last_known_good_generation_pointer(SnapshotGeneration::new(45))
            .expect("existing LKG pointer publishes");
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            46,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );

        let err = store
            .publish_last_known_good_snapshot_generation(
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
        assert_eq!(
            store
                .read_last_known_good_generation_pointer()
                .expect("LKG pointer remains readable"),
            SnapshotGeneration::new(45)
        );
        assert!(!root.join("snapshots").join("generation-46").exists());
        assert_no_last_known_good_temp_pointer_files(&root);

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
    fn last_known_good_pointer_failed_publish_replacement_keeps_existing_pointer_and_removes_temp()
    {
        let root = unique_test_root("last_known_good_pointer_failed_publish_replacement");
        create_generation_dir(&root, 53);
        create_generation_dir(&root, 54);
        let store = SnapshotStore::new(&root);
        store
            .publish_last_known_good_generation_pointer(SnapshotGeneration::new(53))
            .expect("first LKG pointer publish succeeds");

        let err = store
            .publish_last_known_good_generation_pointer_with_replacer(
                SnapshotGeneration::new(54),
                |_, _| {
                    Err(SnapshotStoreError::Io {
                        operation:
                            super::SnapshotStoreIoOperation::ReplaceLastKnownGoodGenerationPointer,
                        kind: std::io::ErrorKind::PermissionDenied,
                    })
                },
            )
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::Io {
                operation: super::SnapshotStoreIoOperation::ReplaceLastKnownGoodGenerationPointer,
                kind: std::io::ErrorKind::PermissionDenied,
            }
        );
        assert_eq!(
            fs::read_to_string(root.join("snapshots").join("last-known-good"))
                .expect("existing LKG pointer remains readable"),
            "generation=53\n"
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

    #[test]
    fn wal_missing_file_reads_as_empty() {
        let root = unique_test_root("wal_missing_file_reads_as_empty");
        let store = SnapshotStore::new(&root);

        let entries = store.read_update_log_entries().expect("missing WAL reads");

        assert_eq!(entries, Vec::<UpdateLogEntry>::new());
        remove_test_root(&root);
    }

    #[test]
    fn wal_appends_and_reads_all_entry_kinds_in_sequence() {
        let root = unique_test_root("wal_appends_and_reads_all_entry_kinds");
        let store = SnapshotStore::new(&root);
        let entries = all_update_log_entry_kinds();

        let append = store
            .append_update_log_entries(&entries)
            .expect("WAL append succeeds");
        let read_back = store
            .read_update_log_entries()
            .expect("WAL entries read back");

        assert_eq!(append.entries_appended(), 4);
        assert_eq!(append.first_sequence(), Some(UpdateSequenceNumber::new(1)));
        assert_eq!(append.last_sequence(), Some(UpdateSequenceNumber::new(4)));
        assert_eq!(append.path(), wal_path(&root).as_path());
        assert_eq!(read_back, entries);

        remove_test_root(&root);
    }

    #[test]
    fn wal_rejects_non_increasing_append_without_changing_file_bytes() {
        let root = unique_test_root("wal_rejects_non_increasing_append");
        let store = SnapshotStore::new(&root);
        let first = vec![UpdateLogEntry::upsert(
            UpdateSequenceNumber::new(10),
            SnapshotGeneration::new(7),
            FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(10)),
        )];
        store
            .append_update_log_entries(&first)
            .expect("initial append succeeds");
        let before = fs::read(wal_path(&root)).expect("WAL bytes read before failed append");

        let err = store
            .append_update_log_entries(&[UpdateLogEntry::tombstone(
                UpdateSequenceNumber::new(10),
                SnapshotGeneration::new(7),
                FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(11)),
            )])
            .unwrap_err();
        let after = fs::read(wal_path(&root)).expect("WAL bytes read after failed append");

        assert_eq!(
            err,
            SnapshotStoreError::UpdateLogValidation(
                UpdateLogValidationError::NonIncreasingSequence {
                    previous: UpdateSequenceNumber::new(10),
                    current: UpdateSequenceNumber::new(10),
                }
            )
        );
        assert_eq!(after, before);

        remove_test_root(&root);
    }

    #[test]
    fn wal_decode_rejects_truncated_bad_magic_and_bad_version_records() {
        let cases = [
            (
                "wal_decode_rejects_truncated_header",
                b"FFW".to_vec(),
                UpdateLogDecodeError::RecordHeaderTooShort {
                    offset: 0,
                    expected: TEST_WAL_RECORD_HEADER_LEN,
                    actual: 3,
                },
            ),
            (
                "wal_decode_rejects_bad_magic",
                test_wal_record_with_header(*b"BADWAL!!", 1, &[]),
                UpdateLogDecodeError::UnsupportedMagic {
                    offset: 0,
                    actual: *b"BADWAL!!",
                },
            ),
            (
                "wal_decode_rejects_bad_version",
                test_wal_record_with_header(TEST_WAL_MAGIC, 2, &[]),
                UpdateLogDecodeError::UnsupportedVersion {
                    offset: 0,
                    version: 2,
                },
            ),
            (
                "wal_decode_rejects_truncated_payload",
                test_wal_header(
                    TEST_WAL_MAGIC,
                    1,
                    4,
                    SegmentPayloadChecksum::from_bytes(&[]),
                ),
                UpdateLogDecodeError::TruncatedPayload {
                    offset: 0,
                    expected: 4,
                    actual: 0,
                },
            ),
        ];

        for (test_name, bytes, expected) in cases {
            let root = unique_test_root(test_name);
            write_wal_bytes(&root, &bytes);
            let store = SnapshotStore::new(&root);

            let err = store.read_update_log_entries().unwrap_err();

            assert_eq!(err, SnapshotStoreError::UpdateLogDecode(expected));
            remove_test_root(&root);
        }
    }

    #[test]
    fn wal_decode_rejects_checksum_mismatch() {
        let root = unique_test_root("wal_decode_rejects_checksum_mismatch");
        let payload = test_upsert_payload(1);
        let mut bytes = test_wal_header(
            TEST_WAL_MAGIC,
            1,
            payload.len() as u64,
            SegmentPayloadChecksum::new(SegmentPayloadChecksum::from_bytes(&payload).get() ^ 1),
        );
        bytes.extend_from_slice(&payload);
        write_wal_bytes(&root, &bytes);
        let store = SnapshotStore::new(&root);

        let err = store.read_update_log_entries().unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::UpdateLogDecode(UpdateLogDecodeError::ChecksumMismatch {
                offset: 0,
                expected: SegmentPayloadChecksum::new(
                    SegmentPayloadChecksum::from_bytes(&payload).get() ^ 1
                ),
                actual: SegmentPayloadChecksum::from_bytes(&payload),
            })
        );
        remove_test_root(&root);
    }

    #[test]
    fn wal_decode_rejects_invalid_utf8_unknown_kind_and_unknown_file_key_tag() {
        let cases = [
            (
                "wal_decode_rejects_unknown_kind",
                {
                    let mut payload = test_upsert_payload(1);
                    payload[16] = 99;
                    test_wal_record_with_header(TEST_WAL_MAGIC, 1, &payload)
                },
                UpdateLogDecodeError::UnknownEntryKind { offset: 0, tag: 99 },
            ),
            (
                "wal_decode_rejects_unknown_file_key_tag",
                {
                    let mut payload = test_upsert_payload(1);
                    payload[22] = 99;
                    test_wal_record_with_header(TEST_WAL_MAGIC, 1, &payload)
                },
                UpdateLogDecodeError::UnknownFileKeyTag { offset: 0, tag: 99 },
            ),
            (
                "wal_decode_rejects_invalid_utf8",
                test_wal_record_with_header(TEST_WAL_MAGIC, 1, &test_rename_payload_invalid_utf8()),
                UpdateLogDecodeError::InvalidUtf8 {
                    offset: 0,
                    field: "rename.new_name",
                },
            ),
        ];

        for (test_name, bytes, expected) in cases {
            let root = unique_test_root(test_name);
            write_wal_bytes(&root, &bytes);
            let store = SnapshotStore::new(&root);

            let err = store.read_update_log_entries().unwrap_err();

            assert_eq!(err, SnapshotStoreError::UpdateLogDecode(expected));
            remove_test_root(&root);
        }
    }

    #[test]
    fn checkpoint_file_missing_reads_as_none() {
        let root = unique_test_root("checkpoint_file_missing_reads_as_none");
        let store = SnapshotStore::new(&root);

        let checkpoint = store
            .read_checkpoint_file()
            .expect("missing checkpoint file reads");

        assert_eq!(checkpoint, None);
        remove_test_root(&root);
    }

    #[test]
    fn checkpoint_file_publishes_and_reads_ordered_journal_checkpoints() {
        let root = unique_test_root("checkpoint_file_publishes_and_reads_ordered");
        let store = SnapshotStore::new(&root);
        let checkpoints = checkpoint_rows();

        let published = store
            .publish_checkpoint_file(
                SnapshotGeneration::new(5),
                SnapshotGeneration::new(7),
                &checkpoints,
            )
            .expect("checkpoint file publishes");
        let loaded = store
            .read_checkpoint_file()
            .expect("checkpoint file reads")
            .expect("checkpoint file exists");

        assert_eq!(published.path(), checkpoint_path(&root).as_path());
        assert_eq!(
            published.checkpoint_generation(),
            SnapshotGeneration::new(5)
        );
        assert_eq!(
            published.durable_snapshot_generation(),
            SnapshotGeneration::new(7)
        );
        assert_eq!(published.journal_checkpoints(), checkpoints.as_slice());
        assert_eq!(loaded.checkpoint_generation(), SnapshotGeneration::new(5));
        assert_eq!(
            loaded.durable_snapshot_generation(),
            SnapshotGeneration::new(7)
        );
        assert_eq!(loaded.journal_checkpoints(), checkpoints.as_slice());

        remove_test_root(&root);
    }

    #[test]
    fn checkpoint_file_replaces_existing_checkpoint_file() {
        let root = unique_test_root("checkpoint_file_replaces_existing");
        let store = SnapshotStore::new(&root);
        store
            .publish_checkpoint_file(
                SnapshotGeneration::new(3),
                SnapshotGeneration::new(3),
                &[JournalCheckpoint::new(
                    VolumeKey::new("volume-old"),
                    10,
                    100,
                )],
            )
            .expect("initial checkpoint publishes");
        let replacement = vec![JournalCheckpoint::new(
            VolumeKey::new("volume-new"),
            20,
            200,
        )];

        store
            .publish_checkpoint_file(
                SnapshotGeneration::new(4),
                SnapshotGeneration::new(4),
                &replacement,
            )
            .expect("replacement checkpoint publishes");
        let loaded = store
            .read_checkpoint_file()
            .expect("checkpoint reads")
            .expect("checkpoint exists");

        assert_eq!(loaded.checkpoint_generation(), SnapshotGeneration::new(4));
        assert_eq!(
            loaded.durable_snapshot_generation(),
            SnapshotGeneration::new(4)
        );
        assert_eq!(loaded.journal_checkpoints(), replacement.as_slice());

        remove_test_root(&root);
    }

    #[test]
    fn checkpoint_file_failed_replacement_keeps_existing_checkpoint_file_and_removes_temp() {
        let root = unique_test_root("checkpoint_file_failed_replacement");
        let store = SnapshotStore::new(&root);
        let original = vec![JournalCheckpoint::new(
            VolumeKey::new("volume-original"),
            30,
            300,
        )];
        store
            .publish_checkpoint_file(
                SnapshotGeneration::new(5),
                SnapshotGeneration::new(5),
                &original,
            )
            .expect("initial checkpoint publishes");

        let err = store
            .publish_checkpoint_file_with_replacer(
                SnapshotGeneration::new(6),
                SnapshotGeneration::new(6),
                &[JournalCheckpoint::new(
                    VolumeKey::new("volume-replacement"),
                    40,
                    400,
                )],
                |_, _| {
                    Err(SnapshotStoreError::Io {
                        operation: super::SnapshotStoreIoOperation::ReplaceCheckpointFile,
                        kind: std::io::ErrorKind::PermissionDenied,
                    })
                },
            )
            .unwrap_err();
        let loaded = store
            .read_checkpoint_file()
            .expect("checkpoint reads after failed replacement")
            .expect("checkpoint still exists");

        assert_eq!(
            err,
            SnapshotStoreError::Io {
                operation: super::SnapshotStoreIoOperation::ReplaceCheckpointFile,
                kind: std::io::ErrorKind::PermissionDenied,
            }
        );
        assert_eq!(loaded.checkpoint_generation(), SnapshotGeneration::new(5));
        assert_eq!(
            loaded.durable_snapshot_generation(),
            SnapshotGeneration::new(5)
        );
        assert_eq!(loaded.journal_checkpoints(), original.as_slice());
        assert_no_checkpoint_temp_files(&root);

        remove_test_root(&root);
    }

    #[test]
    fn checkpoint_file_rejects_checkpoint_generation_after_durable_snapshot_without_mutation() {
        let root = unique_test_root("checkpoint_file_rejects_newer_than_durable");
        let store = SnapshotStore::new(&root);
        store
            .publish_checkpoint_file(
                SnapshotGeneration::new(5),
                SnapshotGeneration::new(5),
                &[JournalCheckpoint::new(
                    VolumeKey::new("volume-before"),
                    30,
                    300,
                )],
            )
            .expect("initial checkpoint publishes");
        let before =
            fs::read(checkpoint_path(&root)).expect("checkpoint bytes read before rejection");

        let err = store
            .publish_checkpoint_file(
                SnapshotGeneration::new(8),
                SnapshotGeneration::new(7),
                &[JournalCheckpoint::new(
                    VolumeKey::new("volume-after"),
                    40,
                    400,
                )],
            )
            .unwrap_err();
        let after =
            fs::read(checkpoint_path(&root)).expect("checkpoint bytes read after rejection");

        assert_eq!(
            err,
            SnapshotStoreError::CheckpointAfterDurableSnapshot {
                checkpoint: SnapshotGeneration::new(8),
                durable_snapshot: SnapshotGeneration::new(7),
            }
        );
        assert_eq!(after, before);

        remove_test_root(&root);
    }

    #[test]
    fn phase05_replay_checkpoint_publishes_only_after_target_generation_is_durable() {
        let root = unique_test_root("phase05_replay_checkpoint_publishes_when_durable");
        let store = SnapshotStore::new(&root);
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("volume-a"), 77, 900);
        let replay = JournalReplayApplyResult::Applied {
            applied_records: 3,
            target_generation: SnapshotGeneration::new(12),
            checkpoint: checkpoint.clone(),
        };

        let published = store
            .publish_replay_checkpoint(&replay, SnapshotGeneration::new(12))
            .expect("replay checkpoint publishes after generation is durable");
        let loaded = store
            .read_checkpoint_file()
            .expect("checkpoint reads")
            .expect("checkpoint exists");

        assert_eq!(
            published.checkpoint_generation(),
            SnapshotGeneration::new(12)
        );
        assert_eq!(
            published.durable_snapshot_generation(),
            SnapshotGeneration::new(12)
        );
        assert_eq!(loaded.journal_checkpoints(), &[checkpoint]);

        remove_test_root(&root);
    }

    #[test]
    fn phase05_replay_checkpoint_rejects_publication_before_target_generation_is_durable() {
        let root = unique_test_root("phase05_replay_checkpoint_rejects_before_durable");
        let store = SnapshotStore::new(&root);
        let original = vec![JournalCheckpoint::new(
            VolumeKey::new("volume-before"),
            70,
            700,
        )];
        store
            .publish_checkpoint_file(
                SnapshotGeneration::new(10),
                SnapshotGeneration::new(10),
                &original,
            )
            .expect("initial checkpoint publishes");
        let before =
            fs::read(checkpoint_path(&root)).expect("checkpoint bytes read before rejection");
        let replay = JournalReplayApplyResult::Applied {
            applied_records: 3,
            target_generation: SnapshotGeneration::new(12),
            checkpoint: JournalCheckpoint::new(VolumeKey::new("volume-after"), 77, 900),
        };

        let err = store
            .publish_replay_checkpoint(&replay, SnapshotGeneration::new(11))
            .unwrap_err();
        let after =
            fs::read(checkpoint_path(&root)).expect("checkpoint bytes read after rejection");

        assert_eq!(
            err,
            SnapshotStoreError::CheckpointAfterDurableSnapshot {
                checkpoint: SnapshotGeneration::new(12),
                durable_snapshot: SnapshotGeneration::new(11),
            }
        );
        assert_eq!(after, before);

        remove_test_root(&root);
    }

    #[test]
    fn phase05_persisted_replay_publishes_generation_before_checkpoint() {
        let root = unique_test_root("phase05_persisted_replay_generation_before_checkpoint");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            20,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        store
            .publish_current_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("initial current publishes");
        let current = store
            .load_current_snapshot_segments(&manifest, expected_schema)
            .expect("current snapshot loads");
        let starting_checkpoint = JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 900);
        let target_checkpoint = JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 901);
        let replay = JournalReplayBatch::new(
            starting_checkpoint,
            target_checkpoint.clone(),
            SnapshotGeneration::new(21),
            vec![JournalReplayRecord::metadata(
                900,
                FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(100)),
                4096,
                ItemTimestamps::new(10, 20, 30, 40),
                0x21,
            )],
        );

        let published = store
            .publish_replayed_current_snapshot_generation(&current, expected_schema, &replay)
            .expect("replayed snapshot generation publishes");
        let loaded_after = store
            .load_current_snapshot_segments(
                &SnapshotManifest::with_segments(
                    expected_schema,
                    SnapshotGeneration::new(21),
                    manifest
                        .segments()
                        .iter()
                        .map(|segment| {
                            SnapshotManifestSegment::new(
                                SnapshotSegmentDescriptor::new(
                                    segment.descriptor().kind(),
                                    SnapshotGeneration::new(21),
                                    segment.descriptor().format_version(),
                                ),
                                segment.logical_name(),
                            )
                        })
                        .collect(),
                    vec![target_checkpoint.clone()],
                ),
                expected_schema,
            )
            .expect("replayed current loads");
        let decoded = decode_snapshot_segment_set(
            loaded_after
                .segments()
                .iter()
                .map(|segment| segment.bytes()),
            SnapshotGeneration::new(21),
            SegmentFormatVersion::new(1),
        )
        .expect("replayed current decodes");
        let checkpoint = store
            .read_checkpoint_file()
            .expect("checkpoint file reads")
            .expect("checkpoint file exists");

        assert_eq!(
            published.snapshot_generation().generation(),
            SnapshotGeneration::new(21)
        );
        assert_eq!(
            published.checkpoint_file().checkpoint_generation(),
            SnapshotGeneration::new(21)
        );
        assert_eq!(checkpoint.journal_checkpoints(), &[target_checkpoint]);
        assert_eq!(decoded.metadata_rows()[0].size_bytes(), 4096);
        assert_eq!(decoded.metadata_rows()[0].attributes(), 0x21);

        remove_test_root(&root);
    }

    #[test]
    fn phase05_persisted_replay_up_to_date_publishes_checkpoint_without_rewriting_generation() {
        let root = unique_test_root("phase05_persisted_replay_up_to_date_no_rewrite");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            20,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        let initial = store
            .publish_current_snapshot_generation(
                &manifest,
                expected_schema,
                segments.iter().map(Vec::as_slice),
            )
            .expect("initial current publishes");
        let current = store
            .load_current_snapshot_segments(&manifest, expected_schema)
            .expect("current snapshot loads");
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 900);
        let replay = JournalReplayBatch::new(
            checkpoint.clone(),
            checkpoint.clone(),
            SnapshotGeneration::new(20),
            Vec::new(),
        );

        let published = store
            .publish_replayed_current_snapshot_generation(&current, expected_schema, &replay)
            .expect("up-to-date replay publishes checkpoint");
        let loaded_checkpoint = store
            .read_checkpoint_file()
            .expect("checkpoint reads")
            .expect("checkpoint exists");

        assert_eq!(published.snapshot_generation(), &initial);
        assert_eq!(
            published.replay_result(),
            &JournalReplayApplyResult::UpToDate {
                checkpoint: checkpoint.clone(),
            }
        );
        assert_eq!(loaded_checkpoint.journal_checkpoints(), &[checkpoint]);
        assert_eq!(
            fs::read(initial.path().join("metadata.bin")).expect("metadata still exists"),
            segments[3]
        );

        remove_test_root(&root);
    }

    #[test]
    fn phase05_dirty_replay_outcome_publishes_dirty_volume_state() {
        let root = unique_test_root("phase05_dirty_replay_outcome_publishes_state");
        let store = SnapshotStore::new(&root);
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 900);
        let state = DirtyVolumeState::new(
            VolumeKey::new("fixture-volume"),
            DirtyVolumeReason::RebuildRequired,
            Some(checkpoint),
        );

        let published = store
            .publish_dirty_volume_state_from_replay_outcome(&JournalReplayCycleOutcome::Dirty(
                state.clone(),
            ))
            .expect("dirty outcome publishes")
            .expect("dirty state published");
        let loaded = store
            .read_dirty_volume_state()
            .expect("dirty state reads")
            .expect("dirty state exists");

        assert_eq!(published.state(), &state);
        assert_eq!(loaded.state(), &state);

        remove_test_root(&root);
    }

    #[test]
    fn phase05_non_dirty_replay_outcome_does_not_publish_dirty_volume_state() {
        let root = unique_test_root("phase05_non_dirty_replay_outcome_skips_state");
        let store = SnapshotStore::new(&root);
        let checkpoint = JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 900);

        let up_to_date = store
            .publish_dirty_volume_state_from_replay_outcome(&JournalReplayCycleOutcome::UpToDate {
                checkpoint: checkpoint.clone(),
            })
            .expect("up-to-date outcome is accepted");
        let applied = store
            .publish_dirty_volume_state_from_replay_outcome(&JournalReplayCycleOutcome::Applied(
                JournalReplayApplyResult::Applied {
                    applied_records: 1,
                    target_generation: SnapshotGeneration::new(21),
                    checkpoint,
                },
            ))
            .expect("applied outcome is accepted");

        assert_eq!(up_to_date, None);
        assert_eq!(applied, None);
        assert!(
            store
                .read_dirty_volume_state()
                .expect("dirty state read succeeds")
                .is_none()
        );

        remove_test_root(&root);
    }

    #[test]
    fn checkpoint_file_decode_rejects_bad_magic_version_and_truncation() {
        let cases = [
            (
                "checkpoint_file_decode_rejects_truncated_header",
                b"FFCHK".to_vec(),
                CheckpointFileDecodeError::HeaderTooShort {
                    expected: TEST_CHECKPOINT_FILE_HEADER_LEN,
                    actual: 5,
                },
            ),
            (
                "checkpoint_file_decode_rejects_bad_magic",
                test_checkpoint_file_with_header(*b"BADCHK!!", 1, &[]),
                CheckpointFileDecodeError::UnsupportedMagic {
                    actual: *b"BADCHK!!",
                },
            ),
            (
                "checkpoint_file_decode_rejects_bad_version",
                test_checkpoint_file_with_header(TEST_CHECKPOINT_FILE_MAGIC, 2, &[]),
                CheckpointFileDecodeError::UnsupportedVersion { version: 2 },
            ),
            (
                "checkpoint_file_decode_rejects_truncated_payload",
                test_checkpoint_header(
                    TEST_CHECKPOINT_FILE_MAGIC,
                    1,
                    8,
                    SegmentPayloadChecksum::from_bytes(&[]),
                ),
                CheckpointFileDecodeError::TruncatedPayload {
                    expected: 8,
                    actual: 0,
                },
            ),
        ];

        for (test_name, bytes, expected) in cases {
            let root = unique_test_root(test_name);
            write_checkpoint_bytes(&root, &bytes);
            let store = SnapshotStore::new(&root);

            let err = store.read_checkpoint_file().unwrap_err();

            assert_eq!(err, SnapshotStoreError::CheckpointFileDecode(expected));
            remove_test_root(&root);
        }
    }

    #[test]
    fn checkpoint_file_decode_rejects_checksum_mismatch_invalid_utf8_and_trailing_payload() {
        let valid_payload = test_checkpoint_payload(
            SnapshotGeneration::new(5),
            SnapshotGeneration::new(5),
            &[JournalCheckpoint::new(VolumeKey::new("volume-a"), 50, 500)],
        );
        let mut trailing_payload = valid_payload.clone();
        trailing_payload.push(0);
        let mut invalid_utf8_payload = Vec::new();
        invalid_utf8_payload.extend_from_slice(&1_u64.to_le_bytes());
        invalid_utf8_payload.extend_from_slice(&1_u64.to_le_bytes());
        invalid_utf8_payload.extend_from_slice(&1_u32.to_le_bytes());
        invalid_utf8_payload.extend_from_slice(&1_u32.to_le_bytes());
        invalid_utf8_payload.push(0xff);
        invalid_utf8_payload.extend_from_slice(&60_u64.to_le_bytes());
        invalid_utf8_payload.extend_from_slice(&600_i64.to_le_bytes());

        let cases = [
            (
                "checkpoint_file_decode_rejects_checksum_mismatch",
                {
                    let mut bytes = test_checkpoint_header(
                        TEST_CHECKPOINT_FILE_MAGIC,
                        1,
                        valid_payload.len() as u64,
                        SegmentPayloadChecksum::new(
                            SegmentPayloadChecksum::from_bytes(&valid_payload).get() ^ 1,
                        ),
                    );
                    bytes.extend_from_slice(&valid_payload);
                    bytes
                },
                CheckpointFileDecodeError::ChecksumMismatch {
                    expected: SegmentPayloadChecksum::new(
                        SegmentPayloadChecksum::from_bytes(&valid_payload).get() ^ 1,
                    ),
                    actual: SegmentPayloadChecksum::from_bytes(&valid_payload),
                },
            ),
            (
                "checkpoint_file_decode_rejects_invalid_utf8",
                test_checkpoint_file_with_header(
                    TEST_CHECKPOINT_FILE_MAGIC,
                    1,
                    &invalid_utf8_payload,
                ),
                CheckpointFileDecodeError::InvalidUtf8 {
                    field: "journal_checkpoint.volume_key",
                },
            ),
            (
                "checkpoint_file_decode_rejects_trailing_payload",
                test_checkpoint_file_with_header(TEST_CHECKPOINT_FILE_MAGIC, 1, &trailing_payload),
                CheckpointFileDecodeError::TrailingPayloadBytes {
                    expected_end: valid_payload.len(),
                    actual_len: trailing_payload.len(),
                },
            ),
        ];

        for (test_name, bytes, expected) in cases {
            let root = unique_test_root(test_name);
            write_checkpoint_bytes(&root, &bytes);
            let store = SnapshotStore::new(&root);

            let err = store.read_checkpoint_file().unwrap_err();

            assert_eq!(err, SnapshotStoreError::CheckpointFileDecode(expected));
            remove_test_root(&root);
        }
    }

    #[test]
    fn dirty_volume_file_missing_reads_as_none() {
        let root = unique_test_root("dirty_volume_file_missing_reads_as_none");
        let store = SnapshotStore::new(&root);

        let dirty = store
            .read_dirty_volume_state()
            .expect("missing dirty volume file reads");

        assert_eq!(dirty, None);
        remove_test_root(&root);
    }

    #[test]
    fn dirty_volume_file_publishes_and_reads_state_with_checkpoint() {
        let root = unique_test_root("dirty_volume_file_publishes_and_reads");
        let store = SnapshotStore::new(&root);
        let state = DirtyVolumeState::new(
            VolumeKey::new("volume-a"),
            DirtyVolumeReason::UntrustedCheckpoint,
            Some(JournalCheckpoint::new(VolumeKey::new("volume-a"), 42, 9001)),
        );

        let published = store
            .publish_dirty_volume_state(&state)
            .expect("dirty volume state publishes");
        let loaded = store
            .read_dirty_volume_state()
            .expect("dirty volume state reads")
            .expect("dirty volume state exists");

        assert_eq!(published.path(), dirty_volume_path(&root).as_path());
        assert_eq!(published.state(), &state);
        assert_eq!(loaded.path(), dirty_volume_path(&root).as_path());
        assert_eq!(loaded.state(), &state);

        remove_test_root(&root);
    }

    #[test]
    fn dirty_volume_file_replaces_existing_state_without_temp_leftovers() {
        let root = unique_test_root("dirty_volume_file_replaces_existing");
        let store = SnapshotStore::new(&root);
        store
            .publish_dirty_volume_state(&DirtyVolumeState::new(
                VolumeKey::new("volume-a"),
                DirtyVolumeReason::UntrustedCheckpoint,
                None,
            ))
            .expect("initial dirty volume state publishes");
        let replacement = DirtyVolumeState::new(
            VolumeKey::new("volume-b"),
            DirtyVolumeReason::RebuildRequired,
            Some(JournalCheckpoint::new(VolumeKey::new("volume-b"), 77, 1234)),
        );

        store
            .publish_dirty_volume_state(&replacement)
            .expect("replacement dirty volume state publishes");
        let loaded = store
            .read_dirty_volume_state()
            .expect("dirty volume state reads")
            .expect("dirty volume state exists");

        assert_eq!(loaded.state(), &replacement);
        assert_no_dirty_volume_temp_files(&root);

        remove_test_root(&root);
    }

    #[test]
    fn dirty_volume_file_failed_replacement_keeps_existing_state_and_removes_temp() {
        let root = unique_test_root("dirty_volume_file_failed_replacement");
        let store = SnapshotStore::new(&root);
        let original = DirtyVolumeState::new(
            VolumeKey::new("volume-original"),
            DirtyVolumeReason::UntrustedCheckpoint,
            None,
        );
        store
            .publish_dirty_volume_state(&original)
            .expect("initial dirty volume state publishes");

        let err = store
            .publish_dirty_volume_state_with_replacer(
                &DirtyVolumeState::new(
                    VolumeKey::new("volume-replacement"),
                    DirtyVolumeReason::RebuildRequired,
                    None,
                ),
                |_, _| {
                    Err(SnapshotStoreError::Io {
                        operation: super::SnapshotStoreIoOperation::ReplaceDirtyVolumeFile,
                        kind: std::io::ErrorKind::PermissionDenied,
                    })
                },
            )
            .unwrap_err();
        let loaded = store
            .read_dirty_volume_state()
            .expect("dirty volume state reads after failed replacement")
            .expect("dirty volume state still exists");

        assert_eq!(
            err,
            SnapshotStoreError::Io {
                operation: super::SnapshotStoreIoOperation::ReplaceDirtyVolumeFile,
                kind: std::io::ErrorKind::PermissionDenied,
            }
        );
        assert_eq!(loaded.state(), &original);
        assert_no_dirty_volume_temp_files(&root);

        remove_test_root(&root);
    }

    #[test]
    fn dirty_volume_file_decode_rejects_bad_magic_unknown_reason_and_invalid_checkpoint_presence() {
        let cases = [
            (
                "dirty_volume_file_decode_rejects_truncated_header",
                b"FFDVT".to_vec(),
                DirtyVolumeFileDecodeError::HeaderTooShort {
                    expected: TEST_DIRTY_VOLUME_FILE_HEADER_LEN,
                    actual: 5,
                },
            ),
            (
                "dirty_volume_file_decode_rejects_bad_magic",
                test_dirty_volume_file_with_header(*b"BADDVT!!", 1, &[]),
                DirtyVolumeFileDecodeError::UnsupportedMagic {
                    actual: *b"BADDVT!!",
                },
            ),
            (
                "dirty_volume_file_decode_rejects_unknown_reason",
                test_dirty_volume_file_with_header(
                    TEST_DIRTY_VOLUME_FILE_MAGIC,
                    1,
                    &[1, 0, 0, 0, b'v', 99, 0],
                ),
                DirtyVolumeFileDecodeError::UnknownReasonTag { tag: 99 },
            ),
            (
                "dirty_volume_file_decode_rejects_invalid_checkpoint_presence",
                test_dirty_volume_file_with_header(
                    TEST_DIRTY_VOLUME_FILE_MAGIC,
                    1,
                    &[1, 0, 0, 0, b'v', 1, 9],
                ),
                DirtyVolumeFileDecodeError::InvalidCheckpointPresence { tag: 9 },
            ),
        ];

        for (name, bytes, expected) in cases {
            let root = unique_test_root(name);
            write_dirty_volume_bytes(&root, &bytes);
            let store = SnapshotStore::new(&root);

            let err = store.read_dirty_volume_state().unwrap_err();

            assert_eq!(err, SnapshotStoreError::DirtyVolumeFileDecode(expected));
            remove_test_root(&root);
        }
    }

    #[test]
    fn observe_recovery_without_checkpoint_or_wal_reports_up_to_date_current_snapshot() {
        let root = unique_test_root("observe_recovery_without_checkpoint_or_wal");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            81,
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
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(81))
            .expect("current pointer publishes");

        let observed = store
            .observe_current_recovery_inputs(&manifest, expected_schema)
            .expect("recovery inputs observe");

        assert_eq!(
            observed.current_snapshot().generation(),
            SnapshotGeneration::new(81)
        );
        assert_eq!(observed.checkpoint_file(), None);
        assert_eq!(observed.update_log_entries(), &[]);
        assert_eq!(
            observed.replay_plan(),
            UpdateLogReplayPlan::UpToDate {
                snapshot_generation: SnapshotGeneration::new(81),
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn observe_recovery_with_matching_checkpoint_and_wal_reports_apply_plan() {
        let root = unique_test_root("observe_recovery_with_matching_checkpoint_and_wal");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            82,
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
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(82))
            .expect("current pointer publishes");
        let checkpoints = checkpoint_rows();
        store
            .publish_checkpoint_file(
                SnapshotGeneration::new(82),
                SnapshotGeneration::new(82),
                &checkpoints,
            )
            .expect("checkpoint publishes");
        let entries = vec![
            UpdateLogEntry::upsert(
                UpdateSequenceNumber::new(1),
                SnapshotGeneration::new(83),
                FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(83)),
            ),
            UpdateLogEntry::rename(
                UpdateSequenceNumber::new(2),
                SnapshotGeneration::new(84),
                FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(83)),
                Some(FileKey::Ntfs64(5)),
                "after-checkpoint.txt",
            ),
        ];
        store
            .append_update_log_entries(&entries)
            .expect("WAL appends");

        let observed = store
            .observe_current_recovery_inputs(&manifest, expected_schema)
            .expect("recovery inputs observe");

        assert_eq!(
            observed.current_snapshot().generation(),
            SnapshotGeneration::new(82)
        );
        assert_eq!(
            observed
                .checkpoint_file()
                .expect("checkpoint observed")
                .journal_checkpoints(),
            checkpoints.as_slice()
        );
        assert_eq!(observed.update_log_entries(), entries.as_slice());
        assert_eq!(
            observed.replay_plan(),
            UpdateLogReplayPlan::Apply {
                snapshot_generation: SnapshotGeneration::new(82),
                first_sequence: UpdateSequenceNumber::new(1),
                last_sequence: UpdateSequenceNumber::new(2),
                target_generation: SnapshotGeneration::new(84),
                entry_count: 2,
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn observe_recovery_rejects_checkpoint_durable_generation_mismatch() {
        let root = unique_test_root("observe_recovery_rejects_checkpoint_mismatch");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            85,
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
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(85))
            .expect("current pointer publishes");
        store
            .publish_checkpoint_file(
                SnapshotGeneration::new(84),
                SnapshotGeneration::new(84),
                &checkpoint_rows(),
            )
            .expect("mismatched checkpoint publishes");

        let err = store
            .observe_current_recovery_inputs(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::CheckpointDurableSnapshotMismatch {
                current: SnapshotGeneration::new(85),
                checkpoint_durable: SnapshotGeneration::new(84),
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn observe_recovery_propagates_wal_decode_errors() {
        let root = unique_test_root("observe_recovery_propagates_wal_decode_errors");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            86,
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
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(86))
            .expect("current pointer publishes");
        write_wal_bytes(&root, &test_wal_record_with_header(*b"BADWAL!!", 1, &[]));

        let err = store
            .observe_current_recovery_inputs(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::UpdateLogDecode(UpdateLogDecodeError::UnsupportedMagic {
                offset: 0,
                actual: *b"BADWAL!!",
            })
        );

        remove_test_root(&root);
    }

    #[test]
    fn observe_recovery_propagates_current_snapshot_load_errors() {
        let root = unique_test_root("observe_recovery_propagates_current_load_errors");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (manifest, segments) = fixture_manifest_and_segments(
            expected_schema,
            87,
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
        create_generation_dir(&root, 88);
        store
            .publish_current_generation_pointer(SnapshotGeneration::new(88))
            .expect("mismatched current pointer publishes");

        let err = store
            .observe_current_recovery_inputs(&manifest, expected_schema)
            .unwrap_err();

        assert_eq!(
            err,
            SnapshotStoreError::CurrentGenerationMismatch {
                expected: SnapshotGeneration::new(87),
                actual: SnapshotGeneration::new(88),
            }
        );

        remove_test_root(&root);
    }

    #[test]
    fn select_recovery_snapshot_uses_current_when_current_loads_cleanly() {
        let root = unique_test_root("select_recovery_snapshot_uses_current");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (current_manifest, current_segments) = fixture_manifest_and_segments(
            expected_schema,
            91,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let (lkg_manifest, lkg_segments) = fixture_manifest_and_segments(
            expected_schema,
            90,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        store
            .publish_current_snapshot_generation(
                &current_manifest,
                expected_schema,
                current_segments.iter().map(Vec::as_slice),
            )
            .expect("current publishes");
        store
            .publish_last_known_good_snapshot_generation(
                &lkg_manifest,
                expected_schema,
                lkg_segments.iter().map(Vec::as_slice),
            )
            .expect("LKG publishes");

        let selection = store.select_recovery_snapshot_segments(
            &current_manifest,
            Some(&lkg_manifest),
            expected_schema,
        );

        match selection {
            SnapshotRecoverySelection::UseCurrent(snapshot) => {
                assert_eq!(snapshot.generation(), SnapshotGeneration::new(91));
                assert_eq!(snapshot.segments().len(), 4);
            }
            other => panic!("expected current recovery selection, got {other:?}"),
        }

        remove_test_root(&root);
    }

    #[test]
    fn select_recovery_snapshot_falls_back_to_lkg_when_current_is_corrupt() {
        let root = unique_test_root("select_recovery_snapshot_falls_back_to_lkg");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (current_manifest, current_segments) = fixture_manifest_and_segments(
            expected_schema,
            92,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let (lkg_manifest, lkg_segments) = fixture_manifest_and_segments(
            expected_schema,
            91,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        let current = store
            .publish_current_snapshot_generation(
                &current_manifest,
                expected_schema,
                current_segments.iter().map(Vec::as_slice),
            )
            .expect("current publishes");
        store
            .publish_last_known_good_snapshot_generation(
                &lkg_manifest,
                expected_schema,
                lkg_segments.iter().map(Vec::as_slice),
            )
            .expect("LKG publishes");
        fs::write(current.path().join("names.bin"), b"bad").expect("current segment corrupts");

        let selection = store.select_recovery_snapshot_segments(
            &current_manifest,
            Some(&lkg_manifest),
            expected_schema,
        );

        match selection {
            SnapshotRecoverySelection::UseLastKnownGood {
                snapshot,
                current_error,
            } => {
                assert_eq!(snapshot.generation(), SnapshotGeneration::new(91));
                assert!(matches!(
                    *current_error,
                    SnapshotStoreError::ManifestSegments(
                        SnapshotManifestSegmentValidationError::SegmentBytes(_)
                    )
                ));
            }
            other => panic!("expected LKG recovery selection, got {other:?}"),
        }

        remove_test_root(&root);
    }

    #[test]
    fn select_recovery_snapshot_rebuilds_when_no_candidate_loads_cleanly() {
        let root = unique_test_root("select_recovery_snapshot_rebuilds");
        let expected_schema = SnapshotSchemaVersion::new(1);
        let (current_manifest, current_segments) = fixture_manifest_and_segments(
            expected_schema,
            93,
            [
                (SnapshotSegmentKind::Items, "items.bin"),
                (SnapshotSegmentKind::Names, "names.bin"),
                (SnapshotSegmentKind::Volumes, "volumes.bin"),
                (SnapshotSegmentKind::Metadata, "metadata.bin"),
            ],
        );
        let store = SnapshotStore::new(&root);
        let current = store
            .publish_current_snapshot_generation(
                &current_manifest,
                expected_schema,
                current_segments.iter().map(Vec::as_slice),
            )
            .expect("current publishes");
        fs::remove_file(current.path().join("volumes.bin")).expect("current segment removes");

        let selection =
            store.select_recovery_snapshot_segments(&current_manifest, None, expected_schema);

        match selection {
            SnapshotRecoverySelection::Rebuild {
                current_error,
                last_known_good_error,
            } => {
                assert_eq!(
                    *current_error,
                    SnapshotStoreError::SegmentFileRead {
                        kind: SnapshotSegmentKind::Volumes,
                        logical_name: "volumes.bin".to_string(),
                        path: current.path().join("volumes.bin"),
                        io_kind: std::io::ErrorKind::NotFound,
                    }
                );
                assert_eq!(last_known_good_error, None);
            }
            other => panic!("expected rebuild recovery selection, got {other:?}"),
        }

        remove_test_root(&root);
    }

    const TEST_WAL_MAGIC: [u8; 8] = *b"FFWAL001";
    const TEST_WAL_RECORD_HEADER_LEN: usize = 8 + 2 + 8 + 8;
    const TEST_CHECKPOINT_FILE_MAGIC: [u8; 8] = *b"FFCHK001";
    const TEST_CHECKPOINT_FILE_HEADER_LEN: usize = 8 + 2 + 8 + 8;
    const TEST_DIRTY_VOLUME_FILE_MAGIC: [u8; 8] = *b"FFDVT001";
    const TEST_DIRTY_VOLUME_FILE_HEADER_LEN: usize = 8 + 2 + 8 + 8;

    fn all_update_log_entry_kinds() -> Vec<UpdateLogEntry> {
        vec![
            UpdateLogEntry::upsert(
                UpdateSequenceNumber::new(1),
                SnapshotGeneration::new(10),
                FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42)),
            ),
            UpdateLogEntry::tombstone(
                UpdateSequenceNumber::new(2),
                SnapshotGeneration::new(10),
                FileIdentity::new(VolumeId::new(2), FileKey::Refs128(0x1234_5678_90ab_cdef)),
            ),
            UpdateLogEntry::rename(
                UpdateSequenceNumber::new(3),
                SnapshotGeneration::new(10),
                FileIdentity::new(VolumeId::new(3), FileKey::FileId128([3; 16])),
                Some(FileKey::Ntfs64(5)),
                "renamed.txt",
            ),
            UpdateLogEntry::checkpoint_boundary(
                UpdateSequenceNumber::new(4),
                SnapshotGeneration::new(10),
                JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 12_345),
            ),
        ]
    }

    fn wal_path(root: &Path) -> PathBuf {
        root.join("wal").join("update-log.ffwal")
    }

    fn checkpoint_path(root: &Path) -> PathBuf {
        root.join("checkpoints").join("current.ffchk")
    }

    fn dirty_volume_path(root: &Path) -> PathBuf {
        root.join("state").join("dirty-volume.ffdirty")
    }

    fn checkpoint_rows() -> Vec<JournalCheckpoint> {
        vec![
            JournalCheckpoint::new(VolumeKey::new("volume-a"), 11, 111),
            JournalCheckpoint::new(VolumeKey::new("volume-b"), 22, 222),
        ]
    }

    fn write_wal_bytes(root: &Path, bytes: &[u8]) {
        let wal_dir = root.join("wal");
        fs::create_dir_all(&wal_dir).expect("WAL directory exists");
        fs::write(wal_dir.join("update-log.ffwal"), bytes).expect("WAL bytes write");
    }

    fn write_checkpoint_bytes(root: &Path, bytes: &[u8]) {
        let checkpoints_dir = root.join("checkpoints");
        fs::create_dir_all(&checkpoints_dir).expect("checkpoint directory exists");
        fs::write(checkpoints_dir.join("current.ffchk"), bytes).expect("checkpoint bytes write");
    }

    fn write_dirty_volume_bytes(root: &Path, bytes: &[u8]) {
        let state_dir = root.join("state");
        fs::create_dir_all(&state_dir).expect("state directory exists");
        fs::write(state_dir.join("dirty-volume.ffdirty"), bytes).expect("dirty volume bytes write");
    }

    fn test_dirty_volume_file_with_header(magic: [u8; 8], version: u16, payload: &[u8]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(TEST_DIRTY_VOLUME_FILE_HEADER_LEN + payload.len());
        bytes.extend_from_slice(&magic);
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&(payload.len() as u64).to_le_bytes());
        bytes.extend_from_slice(
            &SegmentPayloadChecksum::from_bytes(payload)
                .get()
                .to_le_bytes(),
        );
        bytes.extend_from_slice(payload);
        bytes
    }

    fn test_checkpoint_file_with_header(magic: [u8; 8], version: u16, payload: &[u8]) -> Vec<u8> {
        let mut bytes = test_checkpoint_header(
            magic,
            version,
            payload.len() as u64,
            SegmentPayloadChecksum::from_bytes(payload),
        );
        bytes.extend_from_slice(payload);
        bytes
    }

    fn test_checkpoint_header(
        magic: [u8; 8],
        version: u16,
        payload_len: u64,
        checksum: SegmentPayloadChecksum,
    ) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(TEST_CHECKPOINT_FILE_HEADER_LEN);
        bytes.extend_from_slice(&magic);
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&payload_len.to_le_bytes());
        bytes.extend_from_slice(&checksum.get().to_le_bytes());
        bytes
    }

    fn test_checkpoint_payload(
        checkpoint_generation: SnapshotGeneration,
        durable_snapshot_generation: SnapshotGeneration,
        journal_checkpoints: &[JournalCheckpoint],
    ) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&checkpoint_generation.get().to_le_bytes());
        payload.extend_from_slice(&durable_snapshot_generation.get().to_le_bytes());
        payload.extend_from_slice(&(journal_checkpoints.len() as u32).to_le_bytes());
        for checkpoint in journal_checkpoints {
            encode_test_checkpoint_string(&mut payload, checkpoint.volume_key().as_str());
            payload.extend_from_slice(&checkpoint.journal_id().to_le_bytes());
            payload.extend_from_slice(&checkpoint.next_usn().to_le_bytes());
        }
        payload
    }

    fn encode_test_checkpoint_string(payload: &mut Vec<u8>, value: &str) {
        payload.extend_from_slice(&(value.len() as u32).to_le_bytes());
        payload.extend_from_slice(value.as_bytes());
    }

    fn test_wal_record_with_header(magic: [u8; 8], version: u16, payload: &[u8]) -> Vec<u8> {
        let mut bytes = test_wal_header(
            magic,
            version,
            payload.len() as u64,
            SegmentPayloadChecksum::from_bytes(payload),
        );
        bytes.extend_from_slice(payload);
        bytes
    }

    fn test_wal_header(
        magic: [u8; 8],
        version: u16,
        payload_len: u64,
        checksum: SegmentPayloadChecksum,
    ) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(TEST_WAL_RECORD_HEADER_LEN);
        bytes.extend_from_slice(&magic);
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&payload_len.to_le_bytes());
        bytes.extend_from_slice(&checksum.get().to_le_bytes());
        bytes
    }

    fn test_upsert_payload(sequence: u64) -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&sequence.to_le_bytes());
        payload.extend_from_slice(&SnapshotGeneration::new(10).get().to_le_bytes());
        payload.push(1);
        encode_test_identity(
            &mut payload,
            FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42)),
        );
        payload
    }

    fn test_rename_payload_invalid_utf8() -> Vec<u8> {
        let mut payload = Vec::new();
        payload.extend_from_slice(&1_u64.to_le_bytes());
        payload.extend_from_slice(&SnapshotGeneration::new(10).get().to_le_bytes());
        payload.push(3);
        encode_test_identity(
            &mut payload,
            FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(42)),
        );
        payload.push(0);
        payload.extend_from_slice(&1_u32.to_le_bytes());
        payload.push(0xff);
        payload
    }

    fn encode_test_identity(payload: &mut Vec<u8>, identity: FileIdentity) {
        payload.push(1);
        payload.extend_from_slice(&identity.volume_id().get().to_le_bytes());
        encode_test_file_key(payload, identity.file_key());
    }

    fn encode_test_file_key(payload: &mut Vec<u8>, file_key: FileKey) {
        match file_key {
            FileKey::Ntfs64(value) => {
                payload.push(1);
                payload.extend_from_slice(&value.to_le_bytes());
            }
            FileKey::Refs128(value) => {
                payload.push(2);
                payload.extend_from_slice(&value.to_le_bytes());
            }
            FileKey::FileId128(value) => {
                payload.push(3);
                payload.extend_from_slice(&value);
            }
        }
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
            timestamps: ItemTimestamps::zero(),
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

    fn assert_no_checkpoint_temp_files(root: &Path) {
        let checkpoints_dir = root.join("checkpoints");
        if !checkpoints_dir.exists() {
            return;
        }

        let temp_files = fs::read_dir(&checkpoints_dir)
            .expect("checkpoint directory reads")
            .map(|entry| entry.expect("directory entry reads").file_name())
            .filter(|name| name.to_string_lossy().starts_with(".current-checkpoint-"))
            .collect::<Vec<_>>();
        assert_eq!(temp_files, Vec::<std::ffi::OsString>::new());
    }

    fn assert_no_dirty_volume_temp_files(root: &Path) {
        let state_dir = root.join("state");
        if !state_dir.exists() {
            return;
        }

        let temp_files = fs::read_dir(&state_dir)
            .expect("state directory reads")
            .map(|entry| entry.expect("directory entry reads").file_name())
            .filter(|name| name.to_string_lossy().starts_with(".dirty-volume-"))
            .collect::<Vec<_>>();
        assert_eq!(temp_files, Vec::<std::ffi::OsString>::new());
    }
}
