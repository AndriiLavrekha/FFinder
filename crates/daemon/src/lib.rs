//! Service-hosted live replay orchestration for FFinder.

use std::fmt;

use ffinder_core_model::{
    CurrentJournalState, DirtyVolumeReason, DirtyVolumeState, JournalCheckpoint,
    JournalReplayBatch, JournalReplayCycleOutcome, JournalReplayRequest,
    JournalReplayStartDecision, SnapshotGeneration, SnapshotManifest, SnapshotManifestSegment,
    SnapshotSchemaVersion, SnapshotSegmentDescriptor, plan_journal_replay_from_checkpoint,
};
use ffinder_index_store::{SnapshotStore, SnapshotStoreError};
use ffinder_ipc::{ServiceHealth, ServiceState, VolumeFreshness, VolumeStatus};
use ffinder_query_engine::SearchDocument;
use ffinder_winfs_usn::{
    UsnJournalChangeKind, UsnJournalMetadata, UsnJournalReadBatch, UsnJournalReadError,
    UsnJournalReadLimits, UsnJournalReadOptions, UsnRecord, classify_usn_journal_change,
    collect_usn_journal_read_batches,
};

#[derive(Clone, Debug)]
pub struct LiveReplayVolume {
    root: String,
    manifest: SnapshotManifest,
    expected_schema: SnapshotSchemaVersion,
    checkpoint: JournalCheckpoint,
    documents: Vec<SearchDocument>,
}

impl LiveReplayVolume {
    #[must_use]
    pub fn new(
        root: impl Into<String>,
        manifest: SnapshotManifest,
        expected_schema: SnapshotSchemaVersion,
        checkpoint: JournalCheckpoint,
        documents: Vec<SearchDocument>,
    ) -> Self {
        Self {
            root: root.into(),
            manifest,
            expected_schema,
            checkpoint,
            documents,
        }
    }

    #[must_use]
    pub fn root(&self) -> &str {
        &self.root
    }

    #[must_use]
    pub const fn manifest(&self) -> &SnapshotManifest {
        &self.manifest
    }

    #[must_use]
    pub const fn expected_schema(&self) -> SnapshotSchemaVersion {
        self.expected_schema
    }

    #[must_use]
    pub const fn checkpoint(&self) -> &JournalCheckpoint {
        &self.checkpoint
    }

    #[must_use]
    pub fn documents(&self) -> &[SearchDocument] {
        &self.documents
    }

    #[must_use]
    fn advance_to(
        &self,
        generation: SnapshotGeneration,
        checkpoint: JournalCheckpoint,
    ) -> LiveReplayVolume {
        LiveReplayVolume {
            root: self.root.clone(),
            manifest: manifest_for_generation(&self.manifest, generation, checkpoint.clone()),
            expected_schema: self.expected_schema,
            checkpoint,
            documents: self.documents.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LiveReplayTickOutcomeKind {
    Applied,
    UpToDate,
    Dirty,
}

#[derive(Clone, Debug)]
pub struct LiveReplayTickOutcome {
    kind: LiveReplayTickOutcomeKind,
    next_volume: LiveReplayVolume,
    service_state: ServiceState,
}

impl LiveReplayTickOutcome {
    #[must_use]
    pub const fn kind(&self) -> LiveReplayTickOutcomeKind {
        self.kind
    }

    #[must_use]
    pub const fn next_volume(&self) -> &LiveReplayVolume {
        &self.next_volume
    }

    #[must_use]
    pub const fn service_state(&self) -> &ServiceState {
        &self.service_state
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LiveReplayLoopLimits {
    max_ticks: usize,
}

impl LiveReplayLoopLimits {
    #[must_use]
    pub const fn new(max_ticks: usize) -> Self {
        Self { max_ticks }
    }
}

#[derive(Clone, Debug)]
pub struct LiveReplayLoopReport {
    ticks_processed: usize,
    limit_reached: bool,
    last_kind: Option<LiveReplayTickOutcomeKind>,
    volume: LiveReplayVolume,
    service_state: ServiceState,
}

impl LiveReplayLoopReport {
    #[must_use]
    pub const fn ticks_processed(&self) -> usize {
        self.ticks_processed
    }

    #[must_use]
    pub const fn limit_reached(&self) -> bool {
        self.limit_reached
    }

    #[must_use]
    pub const fn last_kind(&self) -> Option<LiveReplayTickOutcomeKind> {
        self.last_kind
    }

    #[must_use]
    pub const fn volume(&self) -> &LiveReplayVolume {
        &self.volume
    }

    #[must_use]
    pub const fn service_state(&self) -> &ServiceState {
        &self.service_state
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LiveReplayError {
    Store(SnapshotStoreError),
    InvalidLimit { name: &'static str, value: usize },
}

impl fmt::Display for LiveReplayError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(error) => write!(formatter, "snapshot store error: {error:?}"),
            Self::InvalidLimit { name, .. } => {
                write!(formatter, "{name} must be greater than zero")
            }
        }
    }
}

impl From<SnapshotStoreError> for LiveReplayError {
    fn from(error: SnapshotStoreError) -> Self {
        Self::Store(error)
    }
}

pub fn run_live_replay_tick<F>(
    store: &SnapshotStore,
    volume: &LiveReplayVolume,
    current_journal: &CurrentJournalState,
    target_generation: SnapshotGeneration,
    fetch_batch: F,
) -> Result<LiveReplayTickOutcome, LiveReplayError>
where
    F: FnOnce(JournalReplayRequest) -> JournalReplayBatch,
{
    match plan_journal_replay_from_checkpoint(volume.checkpoint(), current_journal) {
        JournalReplayStartDecision::Dirty(state) => {
            let replay_outcome = JournalReplayCycleOutcome::Dirty(state.clone());
            store.publish_dirty_volume_state_from_replay_outcome(&replay_outcome)?;
            let service_state = dirty_service_state(volume, &state);
            Ok(LiveReplayTickOutcome {
                kind: LiveReplayTickOutcomeKind::Dirty,
                next_volume: volume.clone(),
                service_state,
            })
        }
        JournalReplayStartDecision::UpToDate { checkpoint } => {
            let next_volume = volume.advance_to(volume.manifest().generation(), checkpoint);
            let service_state = fresh_service_state(&next_volume, volume.manifest().generation());
            Ok(LiveReplayTickOutcome {
                kind: LiveReplayTickOutcomeKind::UpToDate,
                next_volume,
                service_state,
            })
        }
        JournalReplayStartDecision::Replay { from_usn, to_usn } => {
            let current = store
                .load_current_snapshot_segments(volume.manifest(), volume.expected_schema())?;
            let fetched = fetch_batch(JournalReplayRequest { from_usn, to_usn });
            let replay_batch = JournalReplayBatch::new(
                fetched.starting_checkpoint().clone(),
                fetched.target_checkpoint().clone(),
                target_generation,
                fetched.records().to_vec(),
            );
            let published = store.publish_replayed_current_snapshot_generation(
                &current,
                volume.expected_schema(),
                &replay_batch,
            )?;
            let checkpoint = replay_batch.target_checkpoint().clone();
            let next_volume =
                volume.advance_to(published.snapshot_generation().generation(), checkpoint);
            let service_state =
                fresh_service_state(&next_volume, published.snapshot_generation().generation());
            Ok(LiveReplayTickOutcome {
                kind: LiveReplayTickOutcomeKind::Applied,
                next_volume,
                service_state,
            })
        }
    }
}

pub fn run_live_replay_loop<N, F>(
    store: &SnapshotStore,
    mut volume: LiveReplayVolume,
    limits: LiveReplayLoopLimits,
    mut next_journal: N,
    mut fetch_batch: F,
) -> Result<LiveReplayLoopReport, LiveReplayError>
where
    N: FnMut(usize, &LiveReplayVolume) -> Option<(CurrentJournalState, SnapshotGeneration)>,
    F: FnMut(JournalReplayRequest) -> JournalReplayBatch,
{
    if limits.max_ticks == 0 {
        return Err(LiveReplayError::InvalidLimit {
            name: "max_ticks",
            value: limits.max_ticks,
        });
    }

    let mut ticks_processed = 0;
    let mut last_kind = None;
    let mut service_state = fresh_service_state(&volume, volume.manifest().generation());

    for tick in 0..limits.max_ticks {
        let Some((current_journal, target_generation)) = next_journal(tick, &volume) else {
            return Ok(LiveReplayLoopReport {
                ticks_processed,
                limit_reached: false,
                last_kind,
                volume,
                service_state,
            });
        };
        let outcome = run_live_replay_tick(
            store,
            &volume,
            &current_journal,
            target_generation,
            &mut fetch_batch,
        )?;
        ticks_processed += 1;
        last_kind = Some(outcome.kind());
        service_state = outcome.service_state().clone();
        volume = outcome.next_volume().clone();

        if outcome.kind() == LiveReplayTickOutcomeKind::Dirty {
            return Ok(LiveReplayLoopReport {
                ticks_processed,
                limit_reached: false,
                last_kind,
                volume,
                service_state,
            });
        }
    }

    Ok(LiveReplayLoopReport {
        ticks_processed,
        limit_reached: true,
        last_kind,
        volume,
        service_state,
    })
}

pub fn fetch_replay_batch_from_usn_journal<F, M>(
    journal: &UsnJournalMetadata,
    starting_checkpoint: JournalCheckpoint,
    target_generation: SnapshotGeneration,
    limits: UsnJournalReadLimits,
    read_batch: F,
    mut map_record: M,
) -> Result<JournalReplayBatch, UsnJournalReadError>
where
    F: FnMut(&UsnJournalReadOptions) -> Result<UsnJournalReadBatch, UsnJournalReadError>,
    M: FnMut(&UsnRecord, UsnJournalChangeKind) -> Option<ffinder_core_model::JournalReplayRecord>,
{
    let read = collect_usn_journal_read_batches(
        UsnJournalReadOptions::from_start_usn(journal, starting_checkpoint.next_usn()),
        limits,
        read_batch,
    )?;
    let records = read
        .records
        .iter()
        .filter_map(|record| map_record(record, classify_usn_journal_change(record.reason)))
        .collect();
    let target_checkpoint = JournalCheckpoint::new(
        starting_checkpoint.volume_key().clone(),
        starting_checkpoint.journal_id(),
        read.next_usn,
    );
    Ok(JournalReplayBatch::new(
        starting_checkpoint,
        target_checkpoint,
        target_generation,
        records,
    ))
}

fn fresh_service_state(volume: &LiveReplayVolume, generation: SnapshotGeneration) -> ServiceState {
    ServiceState::with_volume_statuses(
        Some(generation),
        ServiceHealth::Ready,
        vec![VolumeStatus::fresh(volume.root().to_owned())],
        volume.documents().to_vec(),
    )
}

fn dirty_service_state(volume: &LiveReplayVolume, state: &DirtyVolumeState) -> ServiceState {
    let (freshness, reason) = match state.reason() {
        DirtyVolumeReason::RebuildRequired => (
            VolumeFreshness::RebuildRequired,
            "journal mismatch requires rebuild",
        ),
        DirtyVolumeReason::UntrustedCheckpoint => (
            VolumeFreshness::Dirty,
            "journal checkpoint is outside retained range",
        ),
    };
    ServiceState::with_volume_statuses(
        Some(volume.manifest().generation()),
        ServiceHealth::RebuildRequired,
        vec![VolumeStatus::dirty(
            volume.root().to_owned(),
            freshness,
            reason,
        )],
        volume.documents().to_vec(),
    )
}

fn manifest_for_generation(
    manifest: &SnapshotManifest,
    generation: SnapshotGeneration,
    checkpoint: JournalCheckpoint,
) -> SnapshotManifest {
    let segments = manifest
        .segments()
        .iter()
        .map(|segment| {
            SnapshotManifestSegment::new(
                SnapshotSegmentDescriptor::new(
                    segment.descriptor().kind(),
                    generation,
                    segment.descriptor().format_version(),
                ),
                segment.logical_name(),
            )
        })
        .collect();
    SnapshotManifest::with_segments(
        manifest.schema_version(),
        generation,
        segments,
        vec![checkpoint],
    )
}
