//! File changes stay tied to a single modal. A job owns a private terminal
//! channel. Replacing a preview discards its receiver, never the active write.
mod draft;
mod rules;
#[cfg(test)]
mod tests;
mod view;

use crate::{
    ChangeInput, ChangeKind, ChangePlan, ChangeReport, ChangeRow, ChangeStatus, ClientFactory,
    FFinderGuiApp, FileActions, FileStamp, IpcRequest, IpcResponse, RootExclusions, egui, space,
    validate_file_name,
};
use draft::{Draft, Preview};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Changes {
    session: Option<Session>,
    probe: Option<Receiver<Result<ChangeStatus, String>>>,
    checked: bool,
    retry_at: Option<Instant>,
    pending: bool,
}

impl Changes {
    pub fn is_open(&self) -> bool {
        self.session.is_some()
    }
    pub fn busy(&self) -> bool {
        self.session
            .as_ref()
            .and_then(|s| s.job.as_ref())
            .is_some_and(|job| job.task.writing())
    }

    fn probe(&mut self, host: &Arc<dyn FileActions>, ctx: &egui::Context) {
        if !self.checked && self.retry_at.is_none_or(|at| Instant::now() >= at) {
            self.checked = true;
            let (send, recv) = mpsc::sync_channel(1);
            let host = host.clone();
            let ctx = ctx.clone();
            if std::thread::Builder::new()
                .spawn(move || {
                    let _ = send.send(host.change_status());
                    ctx.request_repaint();
                })
                .is_ok()
            {
                self.probe = Some(recv);
            }
        }
        if let Some(probe) = &self.probe {
            match probe.try_recv() {
                Err(TryRecvError::Empty) => return,
                Ok(Ok(status)) => self.pending = status.pending,
                // Another window holds the lock. Ask again, or the notice
                // about interrupted changes would never appear.
                Ok(Err(reason)) if reason.contains("busy") => {
                    let pause = Duration::from_secs(2);
                    self.checked = false;
                    self.retry_at = Some(Instant::now() + pause);
                    ctx.request_repaint_after(pause);
                }
                _ => {}
            }
            self.probe = None;
        }
    }
}

struct Session {
    draft: Draft,
    preview: Option<Preview>,
    stage: Stage,
    job: Option<Job>,
    next_preview: Option<Instant>,
    issue: Option<String>,
    focus_cancel: bool,
    page: usize,
    ack_exclusion_warnings: bool,
}

#[derive(Default)]
enum Stage {
    #[default]
    Edit,
    Review(ChangePlan),
    Result(ChangeReport),
    Recovery(ChangeStatus),
    Acknowledge(u128),
    Message(String),
}

#[derive(Default)]
enum Action {
    #[default]
    None,
    Close,
    Back,
    Changed,
    Inspect,
    Review(ChangeKind),
    Apply,
    Recover,
    Explain(u128),
    Acknowledge,
    Locks(String, Option<FileStamp>),
    Retry(ChangeRow),
    CopyInstead,
}

enum Reply {
    Files(Draft),
    Names(Preview),
    Review(ChangePlan),
    Report(ChangeReport, Vec<(String, FileStamp)>),
    Recovery(ChangeStatus),
    Exported(String),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Task {
    Inspect,
    Names,
    Check,
    Apply,
    Recovery,
    Export,
}
impl Task {
    fn writing(self) -> bool {
        matches!(self, Self::Apply | Self::Export)
    }
    fn label(self) -> &'static str {
        match self {
            Self::Inspect => "Checking originals",
            Self::Names => "Updating names",
            Self::Check => "Checking destinations",
            Self::Apply => "Applying reviewed changes",
            Self::Recovery => "Checking recovery",
            Self::Export => "Exporting recovery record",
        }
    }
}

struct Job {
    task: Task,
    cancel: Arc<AtomicBool>,
    receiver: Receiver<Result<Reply, String>>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Session {
    fn new(draft: Draft) -> Self {
        Self {
            draft,
            preview: None,
            stage: Stage::Edit,
            job: None,
            next_preview: None,
            issue: None,
            focus_cancel: true,
            page: 0,
            ack_exclusion_warnings: false,
        }
    }

    fn run(
        &mut self,
        task: Task,
        work: impl FnOnce(&AtomicBool) -> Result<Reply, String> + Send + 'static,
    ) {
        if self.job.is_some() {
            return;
        }
        self.issue = None;
        self.next_preview = None;
        let (sender, receiver) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        match std::thread::Builder::new().spawn(move || {
            let _ = sender.send(work(&flag));
        }) {
            Ok(_) => {
                self.job = Some(Job {
                    task,
                    cancel,
                    receiver,
                })
            }
            Err(e) => self.issue = Some(format!("Could not start worker. {e}")),
        }
    }

    fn set_stage(&mut self, stage: Stage) {
        self.stage = stage;
        self.page = 0;
        self.issue = None;
        self.focus_cancel = true;
        self.ack_exclusion_warnings = false;
    }

    fn edited(&mut self) {
        self.issue = None;
        self.preview = None;
        self.next_preview = Some(Instant::now() + Duration::from_millis(100));
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn poll(&mut self, ctx: &egui::Context) -> Option<Result<Reply, String>> {
        if let Some(job) = &self.job {
            let reply = match job.receiver.try_recv() {
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                    return None;
                }
                Err(TryRecvError::Disconnected) => Err(
                    "The worker stopped unexpectedly. Review recovery before trying again.".into(),
                ),
                Ok(reply) => reply,
            };
            let cancelled = job.cancel.load(Ordering::Relaxed) && !job.task.writing();
            self.job = None;
            if !cancelled {
                return Some(reply);
            }
        }
        if let Some(start) = self.next_preview {
            let delay = start.saturating_duration_since(Instant::now());
            if delay.is_zero() {
                let draft = self.draft.clone();
                self.run(Task::Names, move |cancel| {
                    draft.build(cancel).map(Reply::Names)
                });
            }
            ctx.request_repaint_after(delay);
        }
        None
    }

    fn dispatch(&mut self, action: Action, host: Arc<dyn FileActions>) {
        self.dispatch_with_exclusions(action, host, None, Vec::new(), true);
    }

    fn dispatch_with_exclusions(
        &mut self,
        action: Action,
        host: Arc<dyn FileActions>,
        client_factory: Option<ClientFactory>,
        roots: Vec<(String, String)>,
        roots_loaded: bool,
    ) {
        if matches!(action, Action::Changed)
            && matches!(self.stage, Stage::Edit)
            && self.job.as_ref().is_none_or(|job| job.task == Task::Names)
        {
            self.edited();
            return;
        }
        if self.job.is_some() {
            return;
        }
        match action {
            Action::Back => self.set_stage(Stage::Edit),
            Action::Inspect => {
                self.preview = None;
                let draft = self.draft.clone();
                self.run(Task::Inspect, move |cancel| {
                    draft.inspect(&*host, cancel).map(Reply::Files)
                });
            }
            Action::Review(kind) => {
                let inputs = if matches!(
                    kind,
                    ChangeKind::Rename | ChangeKind::Move | ChangeKind::Copy
                ) {
                    let Some(preview) = &self.preview else { return };
                    if !matches!(self.stage, Stage::Edit)
                        || kind != self.draft.kind
                        || preview.errors > 0
                        || preview.inputs.is_empty()
                    {
                        return;
                    }
                    preview.inputs.clone()
                } else {
                    Vec::new()
                };
                let has_directory = inputs
                    .iter()
                    .any(|input| input.expected.is_some_and(|stamp| stamp.directory));
                let covering: Vec<(String, String)> = if kind == ChangeKind::Copy && has_directory {
                    roots
                        .into_iter()
                        .filter(|(_, root_path)| {
                            inputs.iter().any(|input| {
                                input.expected.is_some_and(|stamp| stamp.directory)
                                    && (space::is_inside(&input.source, root_path)
                                        || space::is_inside(root_path, &input.source))
                            })
                        })
                        .collect()
                } else {
                    Vec::new()
                };
                let unloaded_warning = kind == ChangeKind::Copy && has_directory && !roots_loaded;
                self.draft.kind = kind;
                self.run(Task::Check, move |cancel| {
                    let (exclusions, mut warnings) =
                        fetch_root_exclusions(client_factory, &covering, cancel);
                    if unloaded_warning {
                        warnings.push(
                            "Indexed locations are not loaded yet, so index exclusions could not be checked."
                                .into(),
                        );
                    }
                    let mut plan = host.preview_changes(kind, &inputs, &exclusions, cancel)?;
                    if !warnings.is_empty() {
                        plan.exclusion_warnings.extend(warnings);
                    }
                    if plan.kind != kind || plan.rows.is_empty() || plan.rows.len() > 10_000 {
                        return Err("The host did not return a complete review.".into());
                    }
                    Ok(Reply::Review(plan))
                });
            }
            Action::Apply => {
                if !matches!(
                    &self.stage,
                    Stage::Review(plan)
                        if can_apply(plan)
                            && (plan.exclusion_warnings.is_empty() || self.ack_exclusion_warnings)
                ) {
                    return;
                }
                let Stage::Review(plan) = std::mem::take(&mut self.stage) else {
                    return;
                };
                self.run(Task::Apply, move |cancel| {
                    let pre_snapshot = if plan.kind != ChangeKind::Copy {
                        let items: Vec<(String, FileStamp)> = plan
                            .rows
                            .iter()
                            .filter_map(|row| Some((row.source.clone(), row.stamp?)))
                            .collect();
                        host.tags(None)
                            .ok()
                            .map(|cat| cat.snapshot_for_paths(&items))
                            .unwrap_or_default()
                    } else {
                        Vec::new()
                    };
                    host.apply_changes(&plan, cancel)
                        .map(|report| Reply::Report(report, pre_snapshot))
                });
            }
            Action::Recover => {
                *self = Self::new(Draft::new(ChangeKind::Finish, Vec::new()));
                self.run(Task::Recovery, move |_| {
                    host.change_status().map(Reply::Recovery)
                });
            }
            Action::Explain(id) => self.set_stage(Stage::Acknowledge(id)),
            Action::Acknowledge => {
                let Stage::Acknowledge(id) = self.stage else {
                    return;
                };
                self.set_stage(Stage::Edit);
                self.run(Task::Export, move |_| {
                    host.acknowledge_changes(id).map(Reply::Exported)
                });
            }
            Action::Retry(row) => {
                *self = Self::new(Draft::retry(self.draft.kind, &row));
                self.dispatch(Action::Inspect, host);
            }
            Action::CopyInstead => {
                self.draft.kind = ChangeKind::Copy;
                self.set_stage(Stage::Edit);
                self.edited();
            }
            Action::None | Action::Changed | Action::Close | Action::Locks(..) => {}
        }
    }
}

pub(super) fn fetch_root_exclusions(
    client_factory: Option<ClientFactory>,
    covering: &[(String, String)],
    cancel: &AtomicBool,
) -> (Vec<RootExclusions>, Vec<String>) {
    let mut exclusions = Vec::new();
    let mut warnings = Vec::new();
    if covering.is_empty() {
        return (exclusions, warnings);
    }
    let Some(factory) = client_factory else {
        warnings.push("Index exclusions could not be checked for the selected folders.".into());
        return (exclusions, warnings);
    };
    let mut client = factory();
    let mut seen_ids = std::collections::HashSet::new();
    for (id, root_path) in covering {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if !seen_ids.insert(id.as_str()) {
            continue;
        }
        match client.send(IpcRequest::FolderExclusions {
            id: id.clone(),
            exclusions: None,
        }) {
            Ok(IpcResponse::FolderExclusions {
                id: returned,
                exclusions: rules,
            }) if returned == *id => {
                exclusions.push(RootExclusions {
                    root_path: root_path.clone(),
                    rules,
                });
            }
            Ok(IpcResponse::Error { message, .. }) => {
                let clean: String = message
                    .chars()
                    .filter(|ch| !ch.is_control())
                    .take(240)
                    .collect();
                warnings.push(format!(
                    "Exclusions for {root_path} could not be applied: {clean}"
                ));
            }
            _ => {
                warnings.push(format!(
                    "Exclusions for {root_path} could not be loaded. Review the expanded items carefully."
                ));
            }
        }
    }
    (exclusions, warnings)
}

fn recovering(kind: ChangeKind) -> bool {
    matches!(kind, ChangeKind::Finish | ChangeKind::Restore)
}

fn can_apply(plan: &ChangePlan) -> bool {
    let ready = |row: &ChangeRow| row.blocked.is_none() && row.stamp.is_some();
    // Recovery takes what it can.
    if recovering(plan.kind) {
        plan.rows.iter().any(ready)
    } else {
        !plan.rows.is_empty() && plan.rows.iter().all(ready)
    }
}

impl FFinderGuiApp {
    pub(super) fn start_changes(
        &mut self,
        kind: ChangeKind,
        files: Vec<(String, Option<FileStamp>)>,
    ) {
        if files.is_empty() || files.len() > 1000 {
            self.state.last_action_issue = Some("Choose 1 to 1,000 items to review.".into());
            return;
        }
        self.begin_changes(Draft::new(kind, files), Action::Inspect);
    }

    pub(super) fn review_undo(&mut self) {
        self.begin_changes(
            Draft::new(ChangeKind::Undo, vec![]),
            Action::Review(ChangeKind::Undo),
        );
    }

    pub(super) fn review_recovery(&mut self) {
        self.begin_changes(Draft::new(ChangeKind::Finish, vec![]), Action::Recover);
    }

    pub(super) fn show_recovery_notice(&mut self, ui: &mut egui::Ui) {
        if self.changes.pending {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    "An interrupted file change needs review. Keep this version until resolved.",
                );
                if ui.button("Review recovery").clicked() {
                    self.review_recovery();
                }
            });
        }
    }

    fn begin_changes(&mut self, draft: Draft, action: Action) {
        if self.changes.is_open() {
            return;
        }
        let Some(host) = self.file_actions.clone() else {
            self.state.last_action_issue =
                Some("File actions are unavailable in this window.".into());
            return;
        };
        let mut session = Session::new(draft);
        session.dispatch(action, host);
        self.changes.session = Some(session);
    }

    pub(super) fn drive_changes(&mut self, ctx: &egui::Context) {
        let Some(host) = self.file_actions.clone() else {
            return;
        };
        self.changes.probe(&host, ctx);
        let Some(mut session) = self.changes.session.take() else {
            return;
        };
        let task = session.job.as_ref().map(|job| job.task);
        let writing = task.is_some_and(Task::writing);
        if let Some(reply) = session.poll(ctx) {
            if writing || (task == Some(Task::Check) && reply.is_err()) {
                self.changes.probe = None;
                self.changes.checked = false;
                ctx.request_repaint();
            }
            match reply {
                Ok(Reply::Files(draft)) => {
                    session.draft = draft;
                    session.edited();
                    ctx.request_repaint();
                }
                Ok(Reply::Names(preview)) => session.preview = Some(preview),
                Ok(Reply::Review(plan)) => session.set_stage(Stage::Review(plan)),
                Ok(Reply::Recovery(status)) => {
                    self.changes.pending = status.pending;
                    session.set_stage(Stage::Recovery(status));
                }
                Ok(Reply::Exported(message)) => {
                    self.changes.pending = false;
                    session.set_stage(Stage::Message(message));
                }
                Ok(Reply::Report(report, pre_snapshot)) => {
                    self.changes.pending = report.pending;
                    self.refresh_changes(session.draft.kind, &report, pre_snapshot);
                    session.set_stage(Stage::Result(report));
                }
                Err(reason) => {
                    if writing {
                        self.refresh_status();
                    }
                    session.issue = Some(reason);
                }
            }
        }
        let action = if self.locks.is_some() {
            Action::None
        } else {
            session.show(ctx)
        };
        let roots: Vec<(String, String)> = self
            .state
            .folder_roots
            .iter()
            .map(|root| (root.id.clone(), root.path.clone()))
            .collect();
        let roots_loaded = self.state.folder_roots_loaded;
        match action {
            Action::Close => {
                if let Some(job) = &session.job
                    && job.task.writing()
                {
                    job.cancel.store(true, Ordering::Relaxed);
                } else {
                    return;
                }
            }
            Action::Locks(path, expected) => self.show_locks(path, expected),
            action => session.dispatch_with_exclusions(
                action,
                host,
                Some(self.client_factory.clone()),
                roots,
                roots_loaded,
            ),
        }
        if session.job.is_some() || session.next_preview.is_some() {
            ctx.request_repaint_after(Duration::from_millis(40));
        }
        self.changes.session = Some(session);
    }

    fn refresh_changes(
        &mut self,
        kind: ChangeKind,
        report: &ChangeReport,
        pre_snapshot: Vec<(String, FileStamp)>,
    ) {
        let mut changed = Vec::new();
        let mut remap = Vec::new();
        for row in &report.rows {
            if row.blocked.is_none() {
                changed.push(row.destination.clone());
                if kind != ChangeKind::Copy {
                    changed.push(row.source.clone());
                    if !report.pending
                        && let Some(stamp) = row.stamp
                    {
                        remap.push((row.source.clone(), row.destination.clone(), stamp));
                    }
                }
            }
        }
        if !remap.is_empty() {
            self.shelf.remap(&remap);
            self.remap_tags_after_changes(&remap, pre_snapshot);
        }
        if !changed.is_empty() || report.pending {
            self.state.marked.clear();
            self.refresh_duplicates(&changed);
            self.reload_affected_spaces(&changed);
            self.refresh_status();
        }
    }
}
