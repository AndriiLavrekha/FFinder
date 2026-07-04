use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ffinder_core_model::{
    CurrentJournalState, DirtyVolumeReason, FileIdentity, FileKey, ItemId, ItemKind, ItemLifecycle,
    ItemMetadata, ItemMetadataInput, ItemRecord, ItemTimestamps, JournalCheckpoint,
    JournalReplayBatch, JournalReplayRecord, NameTable, SegmentFormatVersion, SnapshotGeneration,
    SnapshotManifest, SnapshotManifestSegment, SnapshotSchemaVersion, SnapshotSegmentDescriptor,
    SnapshotSegmentKind, VolumeId, VolumeKey, VolumeRecord, VolumeTable,
    decode_snapshot_segment_set, encode_snapshot_segment_set,
};
use ffinder_daemon::{
    LiveReplayLoopLimits, LiveReplayTickOutcomeKind, LiveReplayVolume,
    fetch_replay_batch_from_usn_journal, run_live_replay_loop, run_live_replay_tick,
};
use ffinder_index_store::SnapshotStore;
use ffinder_ipc::{
    ClientIdentity, IpcRequest, IpcResponse, ServiceHealth, VolumeFreshness, VolumeStatus,
};
use ffinder_query_engine::SearchDocument;
use ffinder_winfs_usn::{
    UsnJournalReadBatch, UsnJournalReadLimits, UsnJournalReadOptions, UsnRecord, UsnRecordVersion,
};

#[test]
fn live_replay_tick_publishes_dirty_state_and_status_on_journal_mismatch() {
    let root = unique_test_root("live_replay_tick_dirty_mismatch");
    let store = SnapshotStore::new(&root);
    let expected_schema = SnapshotSchemaVersion::new(1);
    let (manifest, segments) = fixture_manifest_and_segments(expected_schema, 20);
    store
        .publish_current_snapshot_generation(
            &manifest,
            expected_schema,
            segments.iter().map(Vec::as_slice),
        )
        .expect("current snapshot publishes");
    let checkpoint = JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 900);
    let volume = LiveReplayVolume::new(
        r"C:\",
        manifest,
        expected_schema,
        checkpoint.clone(),
        Vec::new(),
    );

    let outcome = run_live_replay_tick(
        &store,
        &volume,
        &CurrentJournalState::new(VolumeKey::new("fixture-volume"), 88, 800, 901),
        SnapshotGeneration::new(21),
        |_| panic!("fetch must not run for dirty journal state"),
    )
    .expect("dirty mismatch is handled");
    let dirty = store
        .read_dirty_volume_state()
        .expect("dirty state reads")
        .expect("dirty state exists");
    let status = status_response(outcome.service_state());

    assert_eq!(outcome.kind(), LiveReplayTickOutcomeKind::Dirty);
    assert_eq!(dirty.state().reason(), DirtyVolumeReason::RebuildRequired);
    assert_eq!(dirty.state().last_checkpoint(), Some(&checkpoint));
    assert_eq!(status.health, ServiceHealth::RebuildRequired);
    assert_eq!(
        status.volume_statuses,
        vec![VolumeStatus::dirty(
            r"C:\",
            VolumeFreshness::RebuildRequired,
            "journal mismatch requires rebuild"
        )]
    );

    remove_test_root(&root);
}

#[test]
fn live_replay_tick_publishes_replayed_generation_and_fresh_status() {
    let root = unique_test_root("live_replay_tick_applied");
    let store = SnapshotStore::new(&root);
    let expected_schema = SnapshotSchemaVersion::new(1);
    let (manifest, segments) = fixture_manifest_and_segments(expected_schema, 20);
    store
        .publish_current_snapshot_generation(
            &manifest,
            expected_schema,
            segments.iter().map(Vec::as_slice),
        )
        .expect("current snapshot publishes");
    let checkpoint = JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 900);
    let volume = LiveReplayVolume::new(
        r"C:\",
        manifest,
        expected_schema,
        checkpoint.clone(),
        Vec::new(),
    );
    let target_checkpoint = JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 901);

    let outcome = run_live_replay_tick(
        &store,
        &volume,
        &CurrentJournalState::new(VolumeKey::new("fixture-volume"), 77, 800, 901),
        SnapshotGeneration::new(21),
        |request| {
            assert_eq!(request.from_usn, 900);
            assert_eq!(request.to_usn, 901);
            JournalReplayBatch::new(
                checkpoint,
                target_checkpoint.clone(),
                SnapshotGeneration::new(21),
                vec![JournalReplayRecord::metadata(
                    900,
                    FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(100)),
                    4096,
                    ItemTimestamps::new(10, 20, 30, 40),
                    0x21,
                )],
            )
        },
    )
    .expect("replay tick applies");
    let status = status_response(outcome.service_state());
    let loaded = store
        .load_current_snapshot_segments(outcome.next_volume().manifest(), expected_schema)
        .expect("replayed current loads");
    let decoded = decode_snapshot_segment_set(
        loaded.segments().iter().map(|segment| segment.bytes()),
        SnapshotGeneration::new(21),
        SegmentFormatVersion::new(1),
    )
    .expect("replayed current decodes");

    assert_eq!(outcome.kind(), LiveReplayTickOutcomeKind::Applied);
    assert_eq!(outcome.next_volume().checkpoint(), &target_checkpoint);
    assert_eq!(status.health, ServiceHealth::Ready);
    assert_eq!(status.generation, Some(SnapshotGeneration::new(21)));
    assert_eq!(status.volume_statuses, vec![VolumeStatus::fresh(r"C:\")]);
    assert_eq!(decoded.metadata_rows()[0].size_bytes(), 4096);
    assert_eq!(decoded.metadata_rows()[0].attributes(), 0x21);

    remove_test_root(&root);
}

#[test]
fn live_replay_loop_processes_many_change_ticks_with_bounded_report() {
    let root = unique_test_root("live_replay_loop_many_ticks");
    let store = SnapshotStore::new(&root);
    let expected_schema = SnapshotSchemaVersion::new(1);
    let (manifest, segments) = fixture_manifest_and_segments(expected_schema, 20);
    store
        .publish_current_snapshot_generation(
            &manifest,
            expected_schema,
            segments.iter().map(Vec::as_slice),
        )
        .expect("current snapshot publishes");
    let volume = LiveReplayVolume::new(
        r"C:\",
        manifest,
        expected_schema,
        JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 900),
        Vec::new(),
    );

    let report = run_live_replay_loop(
        &store,
        volume,
        LiveReplayLoopLimits::new(64),
        |tick, volume| {
            let from = volume.checkpoint().next_usn();
            Some((
                CurrentJournalState::new(VolumeKey::new("fixture-volume"), 77, 800, from + 1),
                SnapshotGeneration::new(21 + tick as u64),
            ))
        },
        |request| {
            JournalReplayBatch::new(
                JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, request.from_usn),
                JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, request.to_usn),
                SnapshotGeneration::new(0),
                vec![JournalReplayRecord::metadata(
                    request.from_usn,
                    FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(100)),
                    request.to_usn as u64,
                    ItemTimestamps::new(1, 2, 3, request.to_usn as u64),
                    0x20,
                )],
            )
        },
    )
    .expect("loop processes bounded ticks");
    let status = status_response(report.service_state());

    assert_eq!(report.ticks_processed(), 64);
    assert!(report.limit_reached());
    assert_eq!(report.last_kind(), Some(LiveReplayTickOutcomeKind::Applied));
    assert_eq!(report.volume().checkpoint().next_usn(), 964);
    assert_eq!(status.generation, Some(SnapshotGeneration::new(84)));
    assert_eq!(status.volume_statuses, vec![VolumeStatus::fresh(r"C:\")]);

    remove_test_root(&root);
}

#[test]
fn live_replay_loop_rejects_zero_tick_limit() {
    let root = unique_test_root("live_replay_loop_zero_limit");
    let store = SnapshotStore::new(&root);
    let expected_schema = SnapshotSchemaVersion::new(1);
    let (manifest, _segments) = fixture_manifest_and_segments(expected_schema, 20);
    let volume = LiveReplayVolume::new(
        r"C:\",
        manifest,
        expected_schema,
        JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 900),
        Vec::<SearchDocument>::new(),
    );

    let err = run_live_replay_loop(
        &store,
        volume,
        LiveReplayLoopLimits::new(0),
        |_, _| None,
        |_| panic!("fetch must not run for invalid limits"),
    )
    .unwrap_err();

    assert_eq!(err.to_string(), "max_ticks must be greater than zero");

    remove_test_root(&root);
}

#[test]
fn winfs_journal_reader_builds_replay_batch_from_safe_usn_batches() {
    let journal = ffinder_winfs_usn::UsnJournalMetadata::new(77, 800, 950, 800, 10_000, 0, 0);
    let checkpoint = JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 900);
    let mut starts = Vec::new();

    let batch = fetch_replay_batch_from_usn_journal(
        &journal,
        checkpoint.clone(),
        SnapshotGeneration::new(21),
        UsnJournalReadLimits::new(2),
        |options: &UsnJournalReadOptions| {
            starts.push(options.start_usn);
            if options.start_usn == 900 {
                Ok(UsnJournalReadBatch {
                    next_usn: 901,
                    records: vec![usn_record(900, 0x0000_0200, "deleted.txt")],
                })
            } else {
                Ok(UsnJournalReadBatch {
                    next_usn: options.start_usn,
                    records: Vec::new(),
                })
            }
        },
        |record, change| {
            assert_eq!(change, ffinder_winfs_usn::UsnJournalChangeKind::Delete);
            Some(JournalReplayRecord::delete(
                record.usn,
                FileIdentity::new(VolumeId::new(1), record.file_key),
            ))
        },
    )
    .expect("safe journal read maps to replay batch");

    assert_eq!(starts, vec![900, 901]);
    assert_eq!(batch.starting_checkpoint(), &checkpoint);
    assert_eq!(
        batch.target_checkpoint(),
        &JournalCheckpoint::new(VolumeKey::new("fixture-volume"), 77, 901)
    );
    assert_eq!(batch.target_generation(), SnapshotGeneration::new(21));
    assert_eq!(
        batch.records(),
        &[JournalReplayRecord::delete(
            900,
            FileIdentity::new(VolumeId::new(1), FileKey::Ntfs64(900))
        )]
    );
}

fn status_response(state: &ffinder_ipc::ServiceState) -> ffinder_ipc::StatusResponse {
    match ffinder_ipc::ServiceCore::new(state.clone()).handle_request(
        ClientIdentity::local_user("S-1-5-21-test"),
        IpcRequest::Status,
    ) {
        IpcResponse::Status(status) => status,
        other => panic!("expected status response, got {other:?}"),
    }
}

fn usn_record(usn: i64, reason: u32, name: &str) -> UsnRecord {
    UsnRecord {
        version: UsnRecordVersion::V2,
        file_key: FileKey::Ntfs64(usn as u64),
        parent_key: FileKey::Ntfs64(5),
        usn,
        reason,
        file_attributes: 0,
        name: name.to_owned(),
    }
}

fn fixture_manifest_and_segments(
    expected_schema: SnapshotSchemaVersion,
    generation: u64,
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
    let logical_names = [
        (SnapshotSegmentKind::Items, "items.bin"),
        (SnapshotSegmentKind::Names, "names.bin"),
        (SnapshotSegmentKind::Volumes, "volumes.bin"),
        (SnapshotSegmentKind::Metadata, "metadata.bin"),
    ];
    let manifest = SnapshotManifest::with_segments(
        expected_schema,
        generation,
        logical_names
            .iter()
            .map(|(kind, logical_name)| {
                SnapshotManifestSegment::new(
                    SnapshotSegmentDescriptor::new(*kind, generation, format_version),
                    *logical_name,
                )
            })
            .collect(),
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
        "ffinder-daemon-{test_name}-{}-{nanos}",
        std::process::id()
    ))
}

fn remove_test_root(root: &Path) {
    if root.exists() {
        fs::remove_dir_all(root).expect("test root cleanup");
    }
}
