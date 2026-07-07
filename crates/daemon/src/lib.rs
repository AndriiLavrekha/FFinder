//! Service-hosted live replay orchestration for FFinder.

use std::collections::VecDeque;
use std::fmt;
use std::path::PathBuf;

use ffinder_core_model::{
    CurrentJournalState, DirtyVolumeReason, DirtyVolumeState, JournalCheckpoint,
    JournalReplayBatch, JournalReplayCycleOutcome, JournalReplayRequest,
    JournalReplayStartDecision, SnapshotGeneration, SnapshotManifest, SnapshotManifestSegment,
    SnapshotSchemaVersion, SnapshotSegmentDescriptor, plan_journal_replay_from_checkpoint,
};
use ffinder_index_store::{SnapshotStore, SnapshotStoreError};
use ffinder_ipc::{
    ClientIdentity, FolderRootWatchEventKind, IpcRequest, IpcResponse, ServiceCore, ServiceHealth,
    ServiceState, VolumeFreshness, VolumeStatus,
};
use ffinder_query_engine::SearchDocument;
use ffinder_winfs_usn::{
    UsnJournalChangeKind, UsnJournalMetadata, UsnJournalReadBatch, UsnJournalReadError,
    UsnJournalReadLimits, UsnJournalReadOptions, UsnRecord, classify_usn_journal_change,
    collect_usn_journal_read_batches,
};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderWatcherEvent {
    root_id: String,
    kind: FolderRootWatchEventKind,
    path: PathBuf,
}

impl FolderWatcherEvent {
    #[must_use]
    pub fn new(root_id: impl Into<String>, kind: FolderRootWatchEventKind, path: PathBuf) -> Self {
        Self {
            root_id: root_id.into(),
            kind,
            path,
        }
    }

    #[must_use]
    pub fn root_id(&self) -> &str {
        &self.root_id
    }

    #[must_use]
    pub const fn kind(&self) -> FolderRootWatchEventKind {
        self.kind
    }

    #[must_use]
    pub fn path(&self) -> &PathBuf {
        &self.path
    }
}

pub trait FolderWatcherRuntime {
    fn poll_once(&mut self) -> Vec<FolderWatcherEvent>;
}

#[derive(Clone, Debug, Default)]
pub struct ScriptedFolderWatcherRuntime {
    batches: VecDeque<Vec<FolderWatcherEvent>>,
}

impl ScriptedFolderWatcherRuntime {
    #[must_use]
    pub fn new(batches: Vec<Vec<FolderWatcherEvent>>) -> Self {
        Self {
            batches: batches.into(),
        }
    }
}

impl FolderWatcherRuntime for ScriptedFolderWatcherRuntime {
    fn poll_once(&mut self) -> Vec<FolderWatcherEvent> {
        self.batches.pop_front().unwrap_or_default()
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FolderWatcherPollLimits {
    max_events_per_poll: usize,
}

impl FolderWatcherPollLimits {
    #[must_use]
    pub const fn new(max_events_per_poll: usize) -> Self {
        Self {
            max_events_per_poll,
        }
    }

    #[must_use]
    pub const fn max_events_per_poll(&self) -> usize {
        self.max_events_per_poll
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FolderWatcherPollError {
    InvalidLimit {
        name: &'static str,
        value: usize,
    },
    EventLimitExceeded {
        max_events_per_poll: usize,
        events_polled: usize,
    },
}

impl fmt::Display for FolderWatcherPollError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLimit { name, .. } => {
                write!(formatter, "{name} must be greater than zero")
            }
            Self::EventLimitExceeded {
                max_events_per_poll,
                events_polled,
            } => write!(
                formatter,
                "folder watcher poll returned {events_polled} events, exceeding limit {max_events_per_poll}"
            ),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderWatcherPollReport {
    events_polled: usize,
    responses: Vec<IpcResponse>,
}

impl FolderWatcherPollReport {
    #[must_use]
    pub const fn events_polled(&self) -> usize {
        self.events_polled
    }

    #[must_use]
    pub fn events_applied(&self) -> usize {
        self.responses.len()
    }

    #[must_use]
    pub fn responses(&self) -> &[IpcResponse] {
        &self.responses
    }
}

pub fn dispatch_folder_watcher_poll_once<R>(
    runtime: &mut R,
    service: &ServiceCore,
    identity: ClientIdentity,
    limits: FolderWatcherPollLimits,
) -> Result<FolderWatcherPollReport, FolderWatcherPollError>
where
    R: FolderWatcherRuntime,
{
    if limits.max_events_per_poll() == 0 {
        return Err(FolderWatcherPollError::InvalidLimit {
            name: "max_events_per_poll",
            value: limits.max_events_per_poll(),
        });
    }

    let events = runtime.poll_once();
    let events_polled = events.len();
    if events_polled > limits.max_events_per_poll() {
        return Err(FolderWatcherPollError::EventLimitExceeded {
            max_events_per_poll: limits.max_events_per_poll(),
            events_polled,
        });
    }

    let responses = events
        .into_iter()
        .map(|event| {
            service.handle_request(
                identity.clone(),
                IpcRequest::FolderRootWatchEvent {
                    id: event.root_id,
                    kind: event.kind,
                    path: event.path.to_string_lossy().to_string(),
                },
            )
        })
        .collect();

    Ok(FolderWatcherPollReport {
        events_polled,
        responses,
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FolderReconciliationError {
    InvalidLimit {
        name: &'static str,
        value: u64,
    },
    DueRootLimitExceeded {
        max_roots_per_tick: usize,
        due_roots: usize,
    },
}

impl fmt::Display for FolderReconciliationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLimit { name, .. } => {
                write!(formatter, "{name} must be greater than zero")
            }
            Self::DueRootLimitExceeded {
                max_roots_per_tick,
                due_roots,
            } => write!(
                formatter,
                "{due_roots} folder roots are due, exceeding per-tick limit {max_roots_per_tick}"
            ),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FolderReconciliationTickLimits {
    max_roots_per_tick: usize,
}

impl FolderReconciliationTickLimits {
    #[must_use]
    pub const fn new(max_roots_per_tick: usize) -> Self {
        Self { max_roots_per_tick }
    }

    #[must_use]
    pub const fn max_roots_per_tick(&self) -> usize {
        self.max_roots_per_tick
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ScheduledFolderRoot {
    id: String,
    next_due_tick: u64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderReconciliationScheduler {
    roots: Vec<ScheduledFolderRoot>,
    interval_ticks: u64,
}

impl FolderReconciliationScheduler {
    #[must_use]
    pub fn new(root_ids: Vec<String>, interval_ticks: u64) -> Self {
        Self::try_new(root_ids, interval_ticks).expect("interval_ticks must be greater than zero")
    }

    pub fn try_new(
        root_ids: Vec<String>,
        interval_ticks: u64,
    ) -> Result<Self, FolderReconciliationError> {
        if interval_ticks == 0 {
            return Err(FolderReconciliationError::InvalidLimit {
                name: "interval_ticks",
                value: interval_ticks,
            });
        }
        Ok(Self {
            roots: root_ids
                .into_iter()
                .map(|id| ScheduledFolderRoot {
                    id,
                    next_due_tick: 0,
                })
                .collect(),
            interval_ticks,
        })
    }

    pub fn next_due_roots(
        &self,
        now_tick: u64,
        max_roots_per_tick: usize,
    ) -> Result<Vec<String>, FolderReconciliationError> {
        if max_roots_per_tick == 0 {
            return Err(FolderReconciliationError::InvalidLimit {
                name: "max_roots_per_tick",
                value: max_roots_per_tick as u64,
            });
        }
        let due = self
            .roots
            .iter()
            .filter(|root| root.next_due_tick <= now_tick)
            .map(|root| root.id.clone())
            .collect::<Vec<_>>();
        if due.len() > max_roots_per_tick {
            return Err(FolderReconciliationError::DueRootLimitExceeded {
                max_roots_per_tick,
                due_roots: due.len(),
            });
        }
        Ok(due)
    }

    pub fn dispatch_due_reconciliations(
        &mut self,
        service: &ServiceCore,
        identity: ClientIdentity,
        now_tick: u64,
        limits: FolderReconciliationTickLimits,
    ) -> Result<FolderReconciliationTickReport, FolderReconciliationError> {
        let due = self.next_due_roots(now_tick, limits.max_roots_per_tick())?;
        let mut responses = Vec::with_capacity(due.len());
        for id in &due {
            responses.push(service.handle_request(
                identity.clone(),
                IpcRequest::FolderRootReconcile {
                    id: id.clone(),
                    force: true,
                },
            ));
        }
        for root in self
            .roots
            .iter_mut()
            .filter(|root| due.iter().any(|id| id == &root.id))
        {
            root.next_due_tick = now_tick.saturating_add(self.interval_ticks);
        }
        Ok(FolderReconciliationTickReport {
            roots_considered: due.len(),
            responses,
        })
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderReconciliationTickReport {
    roots_considered: usize,
    responses: Vec<IpcResponse>,
}

impl FolderReconciliationTickReport {
    #[must_use]
    pub const fn roots_considered(&self) -> usize {
        self.roots_considered
    }

    #[must_use]
    pub fn roots_dispatched(&self) -> usize {
        self.responses.len()
    }

    #[must_use]
    pub fn responses(&self) -> &[IpcResponse] {
        &self.responses
    }
}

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
