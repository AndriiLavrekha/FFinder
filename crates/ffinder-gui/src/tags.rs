//! Local tags UI, identity-verified binding evaluation, Missing items repair,
//! ID-bound tagged smart folders, and simultaneous remap after verified moves.

use super::theme::{self, icon};
use super::*;
use ffinder_user_profile::tags::{
    BindingRemap, SmartSegment, TagAction, TagBinding, TagCatalog, TagColor, format_tag_clause,
};
use std::collections::HashMap;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::Duration;

const COLOR_PRESETS: [(&str, Option<TagColor>); 7] = [
    ("None", None),
    (
        "Blue",
        Some(TagColor {
            r: 59,
            g: 130,
            b: 246,
        }),
    ),
    (
        "Green",
        Some(TagColor {
            r: 34,
            g: 197,
            b: 94,
        }),
    ),
    (
        "Amber",
        Some(TagColor {
            r: 245,
            g: 158,
            b: 11,
        }),
    ),
    (
        "Red",
        Some(TagColor {
            r: 239,
            g: 68,
            b: 68,
        }),
    ),
    (
        "Purple",
        Some(TagColor {
            r: 168,
            g: 85,
            b: 247,
        }),
    ),
    (
        "Slate",
        Some(TagColor {
            r: 100,
            g: 116,
            b: 139,
        }),
    ),
];

fn color_name(color: Option<TagColor>) -> &'static str {
    COLOR_PRESETS
        .iter()
        .find(|(_, preset)| *preset == color)
        .map_or("Custom", |(name, _)| *name)
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct VerifiedBinding {
    pub path: String,
    pub stamp: FileStamp,
    pub tag_ids: Vec<u64>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct MissingBinding {
    pub binding: TagBinding,
    pub reason: String,
}

#[derive(Default)]
struct CheckedBindings {
    verified: Vec<VerifiedBinding>,
    missing: Vec<MissingBinding>,
}

enum Reply {
    Catalog(Result<TagCatalog, String>),
    Checked(Result<(TagCatalog, CheckedBindings), String>),
    Partial {
        catalog: TagCatalog,
        checked: CheckedBindings,
        error: String,
    },
    Remapped(Result<TagCatalog, String>),
}

type QueuedRemap = (Vec<(String, FileStamp)>, Vec<(String, String, FileStamp)>);
type LocalSearchJob = (
    String,
    Arc<AtomicBool>,
    Receiver<Result<TagSearchOutcome, String>>,
);

#[derive(Default)]
pub(super) struct TagState {
    open: bool,
    targets: Vec<(String, Option<FileStamp>)>,
    catalog: Option<TagCatalog>,
    checked: CheckedBindings,
    new_name: String,
    new_color: usize,
    rename_id: Option<u64>,
    rename_text: String,
    smart_name: String,
    smart_meta: String,
    smart_tag_id: Option<u64>,
    relink_paths: HashMap<String, String>,
    tab: TagTab,
    confirm_clear: bool,
    issue: Option<String>,
    notice: Option<String>,
    job: Option<Receiver<Reply>>,
    /// Queued verified rename/move remaps if another tag operation is in flight.
    queued_remap: std::collections::VecDeque<QueuedRemap>,
    /// Active local `tag:` search worker (never sends `tag:` to IPC).
    local_search: Option<LocalSearchJob>,
    /// Pending correction consent for a mixed `tag:` + metadata query.
    consent_query: Option<(String, String)>,
}

pub(super) struct TagSearchOutcome {
    pub query: String,
    pub rows: Vec<GuiSearchResult>,
    pub generation: SnapshotGeneration,
    pub catalog_version: Option<(u128, u64)>,
    pub corrected: Option<String>,
    pub needs_correction_consent: bool,
    pub warnings: Vec<String>,
}

#[derive(Clone, Copy, Default, Eq, PartialEq)]
enum TagTab {
    #[default]
    Manage,
    Missing,
    SmartFolders,
}

impl TagState {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }

    fn spawn(&mut self, work: impl FnOnce() -> Reply + Send + 'static) {
        if self.busy() {
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("tag-catalog".into())
            .spawn(move || {
                let _ = tx.send(work());
            }) {
            Ok(_) => self.job = Some(rx),
            Err(e) => self.issue = Some(e.to_string()),
        }
    }

    #[allow(dead_code)]
    pub(super) fn has_consent_pending(&self) -> bool {
        self.consent_query.is_some()
    }
}

fn filetime_to_seconds(ft: u64) -> u32 {
    ft.checked_sub(116_444_736_000_000_000)
        .map(|t| (t / 10_000_000).min(u32::MAX as u64) as u32)
        .unwrap_or(0)
}

fn stamp_to_gui_result(path: &str, stamp: FileStamp) -> GuiSearchResult {
    let name = display_name_from_path(path);
    let kind = if stamp.directory {
        ffinder_core_model::ItemKind::Directory
    } else {
        ffinder_core_model::ItemKind::File
    };
    GuiSearchResult {
        kind_text: ffinder_query_engine::file_type(&name, kind),
        name,
        path: path.to_owned(),
        size_text: if stamp.directory {
            "—".to_owned()
        } else {
            size_text(stamp.size)
        },
        modified_text: time_text(filetime_to_seconds(stamp.modified)),
        created_text: time_text(filetime_to_seconds(stamp.created)),
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn evaluate_tag_search(
    host: &dyn FileActions,
    client_factory: Option<ClientFactory>,
    original_query: &str,
    tag_names: &[String],
    metadata_query: &str,
    sort: Option<(ffinder_query_engine::SortField, SortDirection)>,
    preferred: Vec<String>,
    root_statuses: Vec<FolderRootStatus>,
    accept_corrected: Option<String>,
    cancel: &AtomicBool,
    today: chrono::NaiveDate,
) -> Result<TagSearchOutcome, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Search cancelled.".into());
    }
    let catalog = host.tags(None)?;
    let catalog_version = Some((catalog.instance(), catalog.revision()));
    let (verified, missing_tags, missing_items) = evaluate_tags(host, &catalog, tag_names);
    let mut warnings = Vec::new();
    if !missing_tags.is_empty() {
        warnings.push(format!("Unknown tag(s): {}.", missing_tags.join(", ")));
        return Ok(TagSearchOutcome {
            query: original_query.to_owned(),
            rows: Vec::new(),
            generation: SnapshotGeneration::new(0),
            catalog_version,
            corrected: None,
            needs_correction_consent: false,
            warnings,
        });
    }
    if missing_items > 0 {
        warnings.push(format!(
            "{missing_items} tagged item(s) could not be verified and were excluded. Open Tags -> Missing items to repair."
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Search cancelled.".into());
    }
    if metadata_query.trim().is_empty() {
        let mut items = verified;
        if let Some((field, dir)) = sort {
            items.sort_by(|(pa, sa), (pb, sb)| {
                let ord = match field {
                    ffinder_query_engine::SortField::Name => fold_name(&display_name_from_path(pa))
                        .cmp(&fold_name(&display_name_from_path(pb))),
                    ffinder_query_engine::SortField::Path => fold_name(pa).cmp(&fold_name(pb)),
                    ffinder_query_engine::SortField::Size => sa.size.cmp(&sb.size),
                    ffinder_query_engine::SortField::Modified => sa.modified.cmp(&sb.modified),
                    ffinder_query_engine::SortField::Created => sa.created.cmp(&sb.created),
                    _ => fold_name(&display_name_from_path(pa))
                        .cmp(&fold_name(&display_name_from_path(pb))),
                };
                if dir == SortDirection::Descending {
                    ord.reverse()
                } else {
                    ord
                }
            });
        }
        let rows: Vec<GuiSearchResult> = items
            .into_iter()
            .map(|(path, stamp)| stamp_to_gui_result(&path, stamp))
            .collect();
        return Ok(TagSearchOutcome {
            query: original_query.to_owned(),
            rows,
            generation: SnapshotGeneration::new(0),
            catalog_version,
            corrected: None,
            needs_correction_consent: false,
            warnings,
        });
    }
    let Some(factory) = client_factory else {
        return Err("Search service is unavailable for metadata filtering.".into());
    };
    let freeze = candidates::freeze_request(
        original_query,
        metadata_query,
        sort,
        preferred,
        accept_corrected,
        root_statuses,
        0,
        today,
    )
    .map_err(|e| e.user_message())?;
    if freeze.preferred_trimmed {
        warnings.push("Preferred paths were trimmed to fit the 64 KiB IPC limit.".into());
    }
    let mut client = factory();
    let report = candidates::collect_candidates(&mut *client, &freeze, cancel, |_| {})
        .map_err(|e| e.user_message())?;
    if report.needs_correction_consent {
        return Ok(TagSearchOutcome {
            query: original_query.to_owned(),
            rows: Vec::new(),
            generation: report.generation.unwrap_or(SnapshotGeneration::new(0)),
            catalog_version,
            corrected: report.corrected,
            needs_correction_consent: true,
            warnings,
        });
    }
    let allowed: std::collections::HashSet<String> = verified
        .into_iter()
        .map(|(p, _)| fold_name(&windows_path(&p)))
        .collect();
    let rows: Vec<GuiSearchResult> = report
        .rows
        .iter()
        .filter(|row| allowed.contains(&fold_name(&windows_path(row.path()))))
        .map(row_to_gui_result)
        .collect();
    if report.partial {
        warnings
            .push("Candidate collection reached the safety limit; results may be partial.".into());
    }
    if report.uncertain_continuity {
        warnings.push("Service process continuity could not be verified.".into());
    }
    warnings.extend(report.coverage_warnings);
    Ok(TagSearchOutcome {
        query: original_query.to_owned(),
        rows,
        generation: report.generation.unwrap_or(SnapshotGeneration::new(0)),
        catalog_version,
        corrected: report.corrected,
        needs_correction_consent: false,
        warnings,
    })
}

fn verify_bindings(host: &dyn FileActions, catalog: &TagCatalog) -> CheckedBindings {
    let mut out = CheckedBindings::default();
    for binding in &catalog.bindings {
        match host.inspect(&binding.path) {
            Ok(actual)
                if actual.volume == binding.stamp.volume
                    && actual.id == binding.stamp.id
                    && actual.created == binding.stamp.created
                    && actual.directory == binding.stamp.directory =>
            {
                out.verified.push(VerifiedBinding {
                    path: binding.path.clone(),
                    stamp: actual,
                    tag_ids: binding.tag_ids.clone(),
                });
            }
            Ok(_) => out.missing.push(MissingBinding {
                binding: binding.clone(),
                reason: "A different file or folder is now at this path.".into(),
            }),
            Err(reason) => out.missing.push(MissingBinding {
                binding: binding.clone(),
                reason,
            }),
        }
    }
    out
}

/// Evaluates positive `tag:` names strictly against live-verified bindings.
/// Returns `(verified_matching_paths, missing_tag_names, missing_item_count)`.
pub(super) fn evaluate_tags(
    host: &dyn FileActions,
    catalog: &TagCatalog,
    tag_names: &[String],
) -> (Vec<(String, FileStamp)>, Vec<String>, usize) {
    let (missing_tags, matched) = catalog.matching_tag_bindings(tag_names);
    if !missing_tags.is_empty() {
        return (Vec::new(), missing_tags, 0);
    }
    let mut verified = Vec::new();
    let mut missing_items = 0usize;
    for binding in matched {
        match host.inspect(&binding.path) {
            Ok(actual)
                if actual.volume == binding.stamp.volume
                    && actual.id == binding.stamp.id
                    && actual.created == binding.stamp.created
                    && actual.directory == binding.stamp.directory =>
            {
                verified.push((binding.path.clone(), actual));
            }
            _ => missing_items += 1,
        }
    }
    (verified, Vec::new(), missing_items)
}

/// Applies verified rename/move remaps to the local tag catalog without ever
/// rolling back completed filesystem changes if the catalog update conflicts.
pub(super) fn remap_after_verified_changes(
    host: &dyn FileActions,
    snapshot: &[(String, FileStamp)],
    changes: &[(String, String, FileStamp)],
) -> Result<Option<TagCatalog>, String> {
    let catalog = host.tags(None)?;
    let mut remaps = Vec::new();
    for (old_path, new_path, old_stamp) in changes {
        let old_norm = windows_path(old_path);
        let new_norm = windows_path(new_path);
        let was_tagged = snapshot.iter().any(|(p, s)| {
            windows_path(p) == old_norm
                && s.volume == old_stamp.volume
                && s.id == old_stamp.id
                && s.created == old_stamp.created
        }) || catalog.bindings.iter().any(|b| {
            windows_path(&b.path) == old_norm
                && b.stamp.volume == old_stamp.volume
                && b.stamp.id == old_stamp.id
                && b.stamp.created == old_stamp.created
        });
        if !was_tagged {
            continue;
        }
        let new_stamp = host.inspect(&new_norm)?;
        if new_stamp.volume != old_stamp.volume
            || new_stamp.id != old_stamp.id
            || new_stamp.created != old_stamp.created
            || new_stamp.directory != old_stamp.directory
        {
            return Err("File identity changed before tags could be updated.".into());
        }
        remaps.push(BindingRemap {
            old_path: old_norm,
            new_path: new_norm,
            old_stamp: *old_stamp,
            new_stamp,
        });
    }
    if remaps.is_empty() {
        return Ok(None);
    }
    let updated = host.tags(Some(catalog.edit(TagAction::Remap(remaps))))?;
    Ok(Some(updated))
}

impl FFinderGuiApp {
    pub(super) fn open_tags(&mut self, paths: Vec<String>) {
        if self.file_actions.is_none() {
            self.state.last_action_issue = Some("Tags need Windows file actions.".into());
            return;
        }
        self.tags.open = true;
        self.tags.issue = None;
        self.tags.notice = None;
        self.tags.confirm_clear = false;
        let host = self.file_actions.clone();
        self.tags.targets = paths
            .into_iter()
            .map(|p| {
                let norm = windows_path(&p);
                let stamp = host.as_ref().and_then(|h| h.inspect(&norm).ok());
                (norm, stamp)
            })
            .collect();
        self.reload_tags();
    }

    fn reload_tags(&mut self) {
        let Some(host) = self.file_actions.clone() else {
            return;
        };
        self.tags.spawn(move || {
            let result = host.tags(None).map(|catalog| {
                let checked = verify_bindings(&*host, &catalog);
                (catalog, checked)
            });
            Reply::Checked(result)
        });
    }

    pub(super) fn remap_tags_after_changes(
        &mut self,
        map: &[(String, String, FileStamp)],
        snapshot: Vec<(String, FileStamp)>,
    ) {
        if map.is_empty() {
            return;
        }
        let Some(host) = self.file_actions.clone() else {
            return;
        };
        if self.tags.busy() {
            self.tags.queued_remap.push_back((snapshot, map.to_vec()));
            return;
        }
        let changes = map.to_vec();
        self.tags.spawn(
            move || match remap_after_verified_changes(&*host, &snapshot, &changes) {
                Ok(Some(catalog)) => Reply::Remapped(Ok(catalog)),
                Ok(None) => Reply::Catalog(host.tags(None)),
                Err(reason) => Reply::Remapped(Err(format!(
                    "Files changed successfully, but tags could not be updated: {reason}"
                ))),
            },
        );
    }

    pub(super) fn cancel_tag_search(&mut self) {
        if let Some((_, cancel, _)) = self.tags.local_search.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.tags.consent_query = None;
    }

    pub(super) fn render_saved_tag_folder(&self, id: u64) -> Result<String, String> {
        let Some(cat) = &self.tags.catalog else {
            return Err("Tag catalog is not loaded yet. Open Tags to refresh it.".into());
        };
        cat.render_smart_folder(id)
    }

    #[cfg(test)]
    pub(super) fn set_tag_catalog_for_test(&mut self, cat: TagCatalog) {
        self.tags.catalog = Some(cat);
    }

    pub(super) fn render_local_hints(&mut self, ui: &mut egui::Ui) -> bool {
        let Some((original, suggested)) = self.tags.consent_query.clone() else {
            return false;
        };
        if self.state.search_text != original {
            self.tags.consent_query = None;
            return false;
        }
        let mut accept = false;
        ui.horizontal_wrapped(|ui| {
            ui.label(egui::RichText::new("No exact matches. Suggested words:").weak());
            ui.label(theme::strong(&suggested));
            if ui.button("Use suggested words").clicked() {
                accept = true;
            }
        });
        if accept
            && let ffinder_query_engine::ClientQuerySplit::Local(local) =
                ffinder_query_engine::split_client_query(&original)
        {
            self.tags.consent_query = None;
            self.start_tag_search_inner(local, Some(suggested));
        }
        true
    }

    pub(super) fn start_tag_search(&mut self, local: ffinder_query_engine::LocalQuery) {
        self.start_tag_search_inner(local, None);
    }

    fn start_tag_search_inner(
        &mut self,
        local: ffinder_query_engine::LocalQuery,
        accept_corrected: Option<String>,
    ) {
        let Some(host) = self.file_actions.clone() else {
            self.state.search_issue = Some(GuiSearchIssue::InvalidQuery {
                message: "Local tag searches need Windows file actions.".into(),
            });
            return;
        };
        let original = self.state.search_text.clone();
        let tag_names: Vec<String> = local.tags.into_iter().map(|t| t.value).collect();
        let metadata_query = local.metadata_query;
        let sort = self.state.sort();
        let preferred = if !metadata_query.trim().is_empty() && sort.is_none() {
            self.state.recent.preferred()
        } else {
            Vec::new()
        };
        let root_statuses = self.state.folder_roots.clone();
        let factory = self.client_factory.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        let today = chrono::Local::now().date_naive();
        let orig_for_thread = original.clone();
        self.state.is_searching = true;
        self.state.search_issue = None;
        self.state.last_action_issue = None;
        match std::thread::Builder::new()
            .name("tag-search".into())
            .spawn(move || {
                let res = evaluate_tag_search(
                    &*host,
                    Some(factory),
                    &orig_for_thread,
                    &tag_names,
                    &metadata_query,
                    sort,
                    preferred,
                    root_statuses,
                    accept_corrected,
                    &flag,
                    today,
                );
                let _ = tx.send(res);
            }) {
            Ok(_) => self.tags.local_search = Some((original, cancel, rx)),
            Err(e) => {
                self.state.is_searching = false;
                self.state.search_issue = Some(GuiSearchIssue::Transport {
                    message: e.to_string(),
                });
            }
        }
    }

    pub(super) fn drive_tags(&mut self, ctx: &egui::Context) {
        if let Some((expected_query, _, rx)) = &self.tags.local_search {
            match rx.try_recv() {
                Ok(result) => {
                    let expected = expected_query.clone();
                    self.tags.local_search = None;
                    if self.state.search_text == expected {
                        self.state.is_searching = false;
                        match result {
                            Ok(outcome) if outcome.needs_correction_consent => {
                                self.tags.consent_query = outcome
                                    .corrected
                                    .clone()
                                    .map(|c| (outcome.query.clone(), c));
                                self.state.corrected = outcome.corrected;
                                self.state.last_action_issue = Some(
                                    "The metadata search suggested a spelling correction; confirm or refine the query before applying tags."
                                        .into(),
                                );
                            }
                            Ok(outcome) => {
                                let stale_catalog = self.tags.catalog.as_ref().is_some_and(|cat| {
                                    outcome
                                        .catalog_version
                                        .is_some_and(|v| v != (cat.instance(), cat.revision()))
                                });
                                if stale_catalog {
                                    self.state.clear_results();
                                    self.state.search_issue = Some(GuiSearchIssue::InvalidQuery {
                                        message:
                                            "Tags changed while searching. Run the search again."
                                                .into(),
                                    });
                                } else {
                                    self.state.result_generation = Some(outcome.generation);
                                    self.state.corrected = outcome.corrected;
                                    self.state.search_results = outcome.rows;
                                    self.state.next_offset = None;
                                    self.state.search_issue = None;
                                    self.state.marked.retain(&self.state.search_results);
                                    if !outcome.warnings.is_empty() {
                                        self.state.last_action_issue =
                                            Some(outcome.warnings.join(" "));
                                    }
                                }
                            }
                            Err(err) => {
                                self.state.clear_results();
                                self.state.search_issue =
                                    Some(GuiSearchIssue::InvalidQuery { message: err });
                            }
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.tags.local_search = None;
                    self.state.is_searching = false;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        let Some(host) = self.file_actions.clone() else {
            return;
        };
        if let Some(rx) = &self.tags.job {
            match rx.try_recv() {
                Ok(Reply::Catalog(Ok(cat))) => {
                    self.tags.catalog = Some(cat);
                    self.tags.issue = None;
                    self.tags.job = None;
                }
                Ok(Reply::Checked(Ok((cat, checked)))) => {
                    self.tags.catalog = Some(cat);
                    self.tags.checked = checked;
                    self.tags.issue = None;
                    self.tags.job = None;
                }
                Ok(Reply::Partial {
                    catalog,
                    checked,
                    error,
                }) => {
                    self.tags.catalog = Some(catalog);
                    self.tags.checked = checked;
                    self.tags.issue = Some(error);
                    self.tags.job = None;
                }
                Ok(Reply::Remapped(Ok(cat))) => {
                    self.tags.catalog = Some(cat);
                    self.tags.job = None;
                }
                Ok(
                    Reply::Catalog(Err(err)) | Reply::Checked(Err(err)) | Reply::Remapped(Err(err)),
                ) => {
                    self.tags.issue = Some(err);
                    self.tags.job = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.tags.issue = Some("Tag operation stopped.".into());
                    self.tags.job = None;
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if !self.tags.busy()
            && let Some((snap, map)) = self.tags.queued_remap.pop_front()
        {
            self.remap_tags_after_changes(&map, snap);
        }
        if !self.tags.open {
            return;
        }
        let mut close = false;
        let mut pending_action: Option<TagAction> = None;
        let mut refresh = false;
        let mut apply_query: Option<(String, Option<u64>)> = None;
        let mut relink: Option<(String, FileStamp, String)> = None;
        let mut assign_targets: Option<(u64, bool)> = None;
        let screen = ctx.screen_rect();
        let modal = egui::Modal::new(egui::Id::new("tags_dialog")).show(ctx, |ui| {
            ui.set_width((screen.width() - 48.0).clamp(240.0, 680.0));
            ui.horizontal_wrapped(|ui| {
                accessible(ui.heading("Tags"), "Tags");
                if self.tags.busy() {
                    ui.spinner();
                } else {
                    close = ui.button("Close").clicked();
                }
            });
            ui.weak("Tags live in local storage without changing filenames or NTFS streams. Paths are stored unencrypted.");
            egui::ScrollArea::vertical()
                .id_salt("tags_body")
                .max_height((screen.height() - 120.0).max(70.0))
                .min_scrolled_height((screen.height() - 120.0).max(70.0))
                .show(ui, |ui| {
                    if let Some(issue) = &self.tags.issue {
                        ui.colored_label(ui.visuals().error_fg_color, issue);
                    }
                    if let Some(notice) = &self.tags.notice {
                        ui.label(notice);
                    }
                    ui.add_enabled_ui(!self.tags.busy(), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui
                                .selectable_label(self.tags.tab == TagTab::Manage, "Tags")
                                .clicked()
                            {
                                self.tags.tab = TagTab::Manage;
                            }
                            let missing_label = if self.tags.checked.missing.is_empty() {
                                "Missing items".to_owned()
                            } else {
                                format!("Missing items ({})", self.tags.checked.missing.len())
                            };
                            if ui
                                .selectable_label(self.tags.tab == TagTab::Missing, missing_label)
                                .clicked()
                            {
                                self.tags.tab = TagTab::Missing;
                            }
                            if ui
                                .selectable_label(
                                    self.tags.tab == TagTab::SmartFolders,
                                    "Tagged searches",
                                )
                                .clicked()
                            {
                                self.tags.tab = TagTab::SmartFolders;
                            }
                            if ui.button("Refresh").clicked() {
                                refresh = true;
                            }
                        });
                        ui.separator();
                        match self.tags.tab {
                            TagTab::Manage => {
                                if !self.tags.targets.is_empty() {
                                    ui.label(format!(
                                        "{} selected item(s) ready for tagging.",
                                        self.tags.targets.len()
                                    ));
                                }
                                ui.horizontal_wrapped(|ui| {
                                    accessible(
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.tags.new_name)
                                                .hint_text("New tag name")
                                                .desired_width(160.0),
                                        ),
                                        "New tag name",
                                    );
                                    egui::ComboBox::from_id_salt("new_tag_color")
                                        .selected_text(COLOR_PRESETS[self.tags.new_color].0)
                                        .show_ui(ui, |ui| {
                                            for (idx, (label, _)) in
                                                COLOR_PRESETS.iter().enumerate()
                                            {
                                                ui.selectable_value(
                                                    &mut self.tags.new_color,
                                                    idx,
                                                    *label,
                                                );
                                            }
                                        });
                                    if ui
                                        .add_enabled(
                                            !self.tags.new_name.trim().is_empty(),
                                            egui::Button::new("Create tag"),
                                        )
                                        .clicked()
                                    {
                                        pending_action = Some(TagAction::CreateTag {
                                            name: self.tags.new_name.clone(),
                                            color: COLOR_PRESETS[self.tags.new_color].1,
                                        });
                                        self.tags.new_name.clear();
                                    }
                                });
                                if let Some(catalog) = &self.tags.catalog {
                                    if catalog.tags.is_empty() {
                                        theme::muted(ui, "No tags yet.");
                                    }
                                    for tag in &catalog.tags {
                                        ui.separator();
                                        ui.horizontal_wrapped(|ui| {
                                            if let Some(c) = tag.color {
                                                let swatch = egui::Color32::from_rgb(c.r, c.g, c.b);
                                                ui.colored_label(swatch, "●");
                                            }
                                            ui.label(theme::strong(&tag.name));
                                            ui.weak(color_name(tag.color));
                                            if ui.button("Filter").clicked() {
                                                apply_query =
                                                    Some((format_tag_clause(&tag.name), None));
                                            }
                                            if !self.tags.targets.is_empty()
                                                && ui.button("Assign to selected").clicked()
                                            {
                                                assign_targets = Some((tag.id, true));
                                            }
                                            if !self.tags.targets.is_empty()
                                                && ui.button("Unassign").clicked()
                                            {
                                                assign_targets = Some((tag.id, false));
                                            }
                                            if ui.button("Rename").clicked() {
                                                self.tags.rename_id = Some(tag.id);
                                                self.tags.rename_text = tag.name.clone();
                                            }
                                            if accessible(
                                                ui.button("Delete"),
                                                &format!("Delete tag {}", tag.name),
                                            )
                                            .clicked()
                                            {
                                                pending_action =
                                                    Some(TagAction::DeleteTag { tag_id: tag.id });
                                            }
                                        });
                                        if self.tags.rename_id == Some(tag.id) {
                                            ui.horizontal_wrapped(|ui| {
                                                accessible(
                                                    ui.add(
                                                        egui::TextEdit::singleline(
                                                            &mut self.tags.rename_text,
                                                        )
                                                        .desired_width(160.0),
                                                    ),
                                                    "Rename tag",
                                                );
                                                if ui.button("Save name").clicked() {
                                                    pending_action = Some(TagAction::RenameTag {
                                                        tag_id: tag.id,
                                                        name: self.tags.rename_text.clone(),
                                                    });
                                                    self.tags.rename_id = None;
                                                }
                                                if ui.button("Cancel").clicked() {
                                                    self.tags.rename_id = None;
                                                }
                                            });
                                        }
                                    }
                                    if !catalog.tags.is_empty()
                                        || !catalog.bindings.is_empty()
                                        || !catalog.smart_folders.is_empty()
                                    {
                                        ui.separator();
                                        if self.tags.confirm_clear {
                                            if ui.button("Confirm clearing all tags").clicked() {
                                                pending_action = Some(TagAction::Clear);
                                                self.tags.confirm_clear = false;
                                            }
                                            if ui.button("Cancel").clicked() {
                                                self.tags.confirm_clear = false;
                                            }
                                        } else if ui.button("Clear tag catalog…").clicked() {
                                            self.tags.confirm_clear = true;
                                        }
                                    }
                                }
                            }
                            TagTab::Missing => {
                                if self.tags.checked.missing.is_empty() {
                                    theme::muted(ui, "No unresolved tag bindings.");
                                }
                                let tag_map: HashMap<u64, String> = self
                                    .tags
                                    .catalog
                                    .as_ref()
                                    .map(|c| {
                                        c.tags.iter().map(|t| (t.id, t.name.clone())).collect()
                                    })
                                    .unwrap_or_default();
                                for entry in &self.tags.checked.missing {
                                    ui.separator();
                                    ui.add(egui::Label::new(&entry.binding.path).wrap());
                                    ui.colored_label(ui.visuals().warn_fg_color, &entry.reason);
                                    let names: Vec<_> = entry
                                        .binding
                                        .tag_ids
                                        .iter()
                                        .filter_map(|id| tag_map.get(id).map(String::as_str))
                                        .collect();
                                    ui.weak(format!("Tags: {}", names.join(", ")));
                                    ui.horizontal_wrapped(|ui| {
                                        let entry_buf = self
                                            .tags
                                            .relink_paths
                                            .entry(entry.binding.path.clone())
                                            .or_default();
                                        accessible(
                                            ui.add(
                                                egui::TextEdit::singleline(entry_buf)
                                                    .id_salt(("relink", &entry.binding.path))
                                                    .hint_text(r"C:\New\Path")
                                                    .desired_width(180.0),
                                            ),
                                            "Relink path",
                                        );
                                        let relink_val = entry_buf.trim().to_owned();
                                        if ui
                                            .add_enabled(
                                                !relink_val.is_empty(),
                                                egui::Button::new("Relink"),
                                            )
                                            .clicked()
                                        {
                                            relink = Some((
                                                entry.binding.path.clone(),
                                                entry.binding.stamp,
                                                relink_val,
                                            ));
                                        }
                                        if ui.button("Forget").clicked() {
                                            pending_action = Some(TagAction::RemoveBinding {
                                                path: entry.binding.path.clone(),
                                                stamp: entry.binding.stamp,
                                            });
                                        }
                                    });
                                }
                            }
                            TagTab::SmartFolders => {
                                ui.weak("Saved in the tag catalog using stable tag IDs. content: filters are never saved.");
                                if let Some(catalog) = &self.tags.catalog {
                                    for sf in &catalog.smart_folders {
                                        ui.separator();
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(theme::strong(&sf.name));
                                            match catalog.render_smart_folder(sf.id) {
                                                Ok(expr) => {
                                                    ui.weak(&expr);
                                                    if ui.button("Open").clicked() {
                                                        apply_query = Some((expr, Some(sf.id)));
                                                    }
                                                }
                                                Err(err) => {
                                                    ui.colored_label(
                                                        ui.visuals().warn_fg_color,
                                                        err,
                                                    );
                                                }
                                            }
                                            if ui.button("Remove").clicked() {
                                                pending_action =
                                                    Some(TagAction::DeleteSmartFolder { id: sf.id });
                                            }
                                        });
                                    }
                                    ui.separator();
                                    ui.horizontal_wrapped(|ui| {
                                        accessible(
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut self.tags.smart_name,
                                                )
                                                .hint_text("Name")
                                                .desired_width(140.0),
                                            ),
                                            "Tagged search name",
                                        );
                                        if !catalog.tags.is_empty() {
                                            let selected_id = self
                                                .tags
                                                .smart_tag_id
                                                .filter(|id| {
                                                    catalog.tags.iter().any(|t| t.id == *id)
                                                })
                                                .unwrap_or(catalog.tags[0].id);
                                            self.tags.smart_tag_id = Some(selected_id);
                                            let selected_name = catalog
                                                .tags
                                                .iter()
                                                .find(|t| t.id == selected_id)
                                                .map_or("", |t| t.name.as_str());
                                            egui::ComboBox::from_id_salt("smart_tag_selector")
                                                .selected_text(selected_name)
                                                .show_ui(ui, |ui| {
                                                    for tag in &catalog.tags {
                                                        ui.selectable_value(
                                                            &mut self.tags.smart_tag_id,
                                                            Some(tag.id),
                                                            &tag.name,
                                                        );
                                                    }
                                                });
                                        }
                                        accessible(
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut self.tags.smart_meta,
                                                )
                                                .hint_text("e.g. ext:pdf")
                                                .desired_width(140.0),
                                            ),
                                            "Extra metadata filter",
                                        );
                                        if let Some(tag_id) = self.tags.smart_tag_id
                                            && ui
                                                .add_enabled(
                                                    !self.tags.smart_name.trim().is_empty(),
                                                    egui::Button::new("Save tagged search"),
                                                )
                                                .clicked()
                                        {
                                            let meta = self.tags.smart_meta.trim();
                                            let meta_ok = meta.is_empty()
                                                || matches!(
                                                    ffinder_query_engine::split_client_query(meta),
                                                    ffinder_query_engine::ClientQuerySplit::Ordinary
                                                );
                                            if meta_ok {
                                                let mut segments = vec![SmartSegment::TagId(tag_id)];
                                                if !meta.is_empty() {
                                                    segments.push(SmartSegment::Metadata(
                                                        meta.to_owned(),
                                                    ));
                                                }
                                                pending_action = Some(TagAction::SaveSmartFolder {
                                                    name: self.tags.smart_name.clone(),
                                                    segments,
                                                });
                                                self.tags.smart_name.clear();
                                                self.tags.smart_meta.clear();
                                            } else {
                                                self.tags.issue = Some(
                                                    "Extra filter must be ordinary metadata only (no tag: or content:)."
                                                        .into(),
                                                );
                                            }
                                        }
                                    });
                                    if let ffinder_query_engine::ClientQuerySplit::Local(local) =
                                        ffinder_query_engine::split_client_query(
                                            &self.state.search_text,
                                        )
                                        && local.content.is_none()
                                        && !local.tags.is_empty()
                                        && !self.tags.smart_name.trim().is_empty()
                                        && ui.button("Save current tagged query").clicked()
                                    {
                                        let mut segments = Vec::new();
                                        let mut missing = None;
                                        for clause in &local.tags {
                                            let folded: String = clause
                                                .value
                                                .trim()
                                                .chars()
                                                .flat_map(char::to_lowercase)
                                                .collect();
                                            if let Some(tag) = catalog.tags.iter().find(|t| {
                                                t.name
                                                    .chars()
                                                    .flat_map(char::to_lowercase)
                                                    .collect::<String>()
                                                    == folded
                                            }) {
                                                segments.push(SmartSegment::TagId(tag.id));
                                            } else {
                                                missing = Some(clause.value.clone());
                                                break;
                                            }
                                        }
                                        if let Some(name) = missing {
                                            self.tags.issue = Some(format!(
                                                "Create tag '{name}' before saving this search."
                                            ));
                                        } else {
                                            if !local.metadata_query.trim().is_empty() {
                                                segments.push(SmartSegment::Metadata(
                                                    local.metadata_query.trim().to_owned(),
                                                ));
                                            }
                                            pending_action = Some(TagAction::SaveSmartFolder {
                                                name: self.tags.smart_name.clone(),
                                                segments,
                                            });
                                            self.tags.smart_name.clear();
                                        }
                                    }
                                }
                            }
                        }
                    });
                });
        });
        if close || modal.should_close() {
            self.tags.open = false;
            return;
        }
        if refresh {
            self.reload_tags();
        } else if let Some((tag_id, assign)) = assign_targets {
            let Some(catalog) = self.tags.catalog.clone() else {
                return;
            };
            let targets = self.tags.targets.clone();
            self.tags.spawn(move || {
                let mut current = catalog;
                let mut first_error = None;
                for (path, expected_stamp) in targets {
                    let stamp = match host.inspect(&path) {
                        Ok(s) => s,
                        Err(e) => {
                            first_error = Some(e);
                            break;
                        }
                    };
                    if let Some(exp) = expected_stamp
                        && (exp.volume != stamp.volume
                            || exp.id != stamp.id
                            || exp.created != stamp.created
                            || exp.directory != stamp.directory)
                    {
                        first_error =
                            Some("An item changed after Tags opened. Refresh and retry.".into());
                        break;
                    }
                    let act = if assign {
                        TagAction::Assign {
                            path,
                            stamp,
                            tag_id,
                        }
                    } else {
                        TagAction::Unassign {
                            path,
                            stamp,
                            tag_id,
                        }
                    };
                    match host.tags(Some(current.edit(act))) {
                        Ok(updated) => current = updated,
                        Err(e) => {
                            first_error = Some(e);
                            break;
                        }
                    }
                }
                let checked = verify_bindings(&*host, &current);
                if let Some(error) = first_error {
                    Reply::Partial {
                        catalog: current,
                        checked,
                        error,
                    }
                } else {
                    Reply::Checked(Ok((current, checked)))
                }
            });
        } else if let Some((old_path, old_stamp, new_path)) = relink {
            let Some(catalog) = self.tags.catalog.clone() else {
                return;
            };
            self.tags.spawn(move || {
                let new_stamp = match host.inspect(&new_path) {
                    Ok(s) => s,
                    Err(e) => return Reply::Catalog(Err(e)),
                };
                let res = host
                    .tags(Some(catalog.edit(TagAction::Relink {
                        old_path,
                        old_stamp,
                        new_path: windows_path(&new_path),
                        new_stamp,
                    })))
                    .map(|c| {
                        let checked = verify_bindings(&*host, &c);
                        (c, checked)
                    });
                Reply::Checked(res)
            });
        } else if let Some(action) = pending_action {
            let Some(catalog) = self.tags.catalog.clone() else {
                return;
            };
            self.tags.spawn(move || {
                let res = host.tags(Some(catalog.edit(action))).map(|c| {
                    let checked = verify_bindings(&*host, &c);
                    (c, checked)
                });
                Reply::Checked(res)
            });
        } else if let Some((expr, sf_id)) = apply_query {
            self.tags.open = false;
            self.replace_query(ctx, expr);
            self.set_active_smart_folder(sf_id);
        }
        let _ = icon::FOLDER;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct FakeTagHost {
        catalog: Mutex<TagCatalog>,
        stamps: Mutex<HashMap<String, Result<FileStamp, String>>>,
        fail_writes: bool,
    }
    impl FileActions for FakeTagHost {
        fn copy(&self, _: &[String]) -> Result<(), String> {
            Ok(())
        }
        fn drag(&self, _: &[String]) -> Result<(), String> {
            Ok(())
        }
        fn seen(&self, _: &str) -> Result<crate::Seen, String> {
            Ok(None)
        }
        fn recycle(&self, _: &[(String, crate::Seen)]) -> Result<(), String> {
            Ok(())
        }
        fn picture(&self, _: &str, _: u32) -> Result<crate::Picture, String> {
            Err("none".into())
        }
        fn identity(&self, _: &std::fs::File) -> Option<(u64, [u8; 16])> {
            None
        }
        fn inspect(&self, path: &str) -> Result<FileStamp, String> {
            self.stamps
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .unwrap_or_else(|| Err("missing".into()))
        }
        fn tags(
            &self,
            edit: Option<ffinder_user_profile::tags::TagEdit>,
        ) -> Result<TagCatalog, String> {
            let mut cat = self.catalog.lock().unwrap();
            if let Some(edit) = edit {
                if self.fail_writes {
                    return Err("disk busy".into());
                }
                *cat = cat.clone().apply(edit, 77)?;
            }
            Ok(cat.clone())
        }
    }

    fn make_stamp(id: u8) -> FileStamp {
        FileStamp {
            volume: 1,
            id: [id; 16],
            created: 100 + id as u64,
            modified: 200,
            size: 42,
            directory: false,
        }
    }

    #[test]
    fn rename_tag_keeps_bindings_and_file_names() {
        let host = FakeTagHost {
            catalog: Mutex::new(TagCatalog::default()),
            stamps: Mutex::new(HashMap::from([
                (r"C:\a.txt".into(), Ok(make_stamp(1))),
                (r"C:\b.txt".into(), Ok(make_stamp(2))),
            ])),
            fail_writes: false,
        };
        let cat = host.tags(None).unwrap();
        let cat = host
            .tags(Some(cat.edit(TagAction::CreateTag {
                name: "Work".into(),
                color: Some(TagColor {
                    r: 59,
                    g: 130,
                    b: 246,
                }),
            })))
            .unwrap();
        let cat = host
            .tags(Some(cat.edit(TagAction::CreateTag {
                name: "Legal".into(),
                color: None,
            })))
            .unwrap();
        let (work_id, legal_id) = (cat.tags[0].id, cat.tags[1].id);
        let cat = host
            .tags(Some(cat.edit(TagAction::Assign {
                path: r"C:\a.txt".into(),
                stamp: make_stamp(1),
                tag_id: work_id,
            })))
            .unwrap();
        let cat = host
            .tags(Some(cat.edit(TagAction::Assign {
                path: r"C:\a.txt".into(),
                stamp: make_stamp(1),
                tag_id: legal_id,
            })))
            .unwrap();
        let cat = host
            .tags(Some(cat.edit(TagAction::Assign {
                path: r"C:\b.txt".into(),
                stamp: make_stamp(2),
                tag_id: work_id,
            })))
            .unwrap();
        let (hits, missing_tags, missing_items) =
            evaluate_tags(&host, &cat, &["work".into(), "LEGAL".into()]);
        assert!(missing_tags.is_empty());
        assert_eq!(missing_items, 0);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, r"C:\a.txt");
        let cat = host
            .tags(Some(cat.edit(TagAction::RenameTag {
                tag_id: work_id,
                name: "Client Work".into(),
            })))
            .unwrap();
        assert_eq!(cat.bindings[0].path, r"C:\a.txt");
        let (hits2, _, _) = evaluate_tags(&host, &cat, &["Client Work".into()]);
        assert_eq!(hits2.len(), 2);
    }

    #[test]
    fn replacement_and_alias_do_not_inherit_tags() {
        let host = FakeTagHost {
            catalog: Mutex::new(TagCatalog::default()),
            stamps: Mutex::new(HashMap::from([
                // Replaced object at C:\a.txt has id 99 instead of 1.
                (r"C:\a.txt".into(), Ok(make_stamp(99))),
                // Unchanged object at C:\b.txt.
                (r"C:\b.txt".into(), Ok(make_stamp(2))),
            ])),
            fail_writes: false,
        };
        let cat = host.tags(None).unwrap();
        let cat = host
            .tags(Some(cat.edit(TagAction::CreateTag {
                name: "Tax".into(),
                color: None,
            })))
            .unwrap();
        let tag_id = cat.tags[0].id;
        let cat = host
            .tags(Some(cat.edit(TagAction::Assign {
                path: r"C:\a.txt".into(),
                stamp: make_stamp(1),
                tag_id,
            })))
            .unwrap();
        let checked = verify_bindings(&host, &cat);
        assert!(checked.verified.is_empty());
        assert_eq!(checked.missing.len(), 1);
        // Failed catalog write during remap reports Err cleanly without mutating files.
        let fail_host = FakeTagHost {
            catalog: Mutex::new(cat.clone()),
            stamps: Mutex::new(HashMap::from([(r"C:\moved.txt".into(), Ok(make_stamp(1)))])),
            fail_writes: true,
        };
        let res = remap_after_verified_changes(
            &fail_host,
            &[(r"C:\a.txt".into(), make_stamp(1))],
            &[(r"C:\a.txt".into(), r"C:\moved.txt".into(), make_stamp(1))],
        );
        assert!(res.is_err());
    }

    #[test]
    fn smart_folder_ids_and_combined_tag_metadata_search() {
        let host = FakeTagHost {
            catalog: Mutex::new(TagCatalog::default()),
            stamps: Mutex::new(HashMap::from([
                (r"C:\d\f1200.txt".into(), Ok(make_stamp(1))),
                (r"C:\d\f0001.txt".into(), Ok(make_stamp(2))),
                (r"C:\d\swap_a.txt".into(), Ok(make_stamp(10))),
                (r"C:\d\swap_b.txt".into(), Ok(make_stamp(11))),
            ])),
            fail_writes: false,
        };
        let cat = host.tags(None).unwrap();
        let cat = host
            .tags(Some(cat.edit(TagAction::CreateTag {
                name: "Work".into(),
                color: None,
            })))
            .unwrap();
        let tag_id = cat.tags[0].id;
        let cat = host
            .tags(Some(cat.edit(TagAction::Assign {
                path: r"C:\d\f1200.txt".into(),
                stamp: make_stamp(1),
                tag_id,
            })))
            .unwrap();
        let cat = host
            .tags(Some(cat.edit(TagAction::SaveSmartFolder {
                name: "Work docs".into(),
                segments: vec![
                    SmartSegment::TagId(tag_id),
                    SmartSegment::Metadata("ext:txt".into()),
                ],
            })))
            .unwrap();
        let sf_id = cat.smart_folders[0].id;
        assert_eq!(cat.render_smart_folder(sf_id).unwrap(), "tag:Work ext:txt");
        let cat = host
            .tags(Some(cat.edit(TagAction::RenameTag {
                tag_id,
                name: "Client Work".into(),
            })))
            .unwrap();
        assert_eq!(
            cat.render_smart_folder(sf_id).unwrap(),
            "tag:\"Client Work\" ext:txt"
        );
        // Combined tag + metadata search paginates 1,201 rows and matches row 1,200.
        #[derive(Clone)]
        struct PagedClient;
        impl GuiIpcClient for PagedClient {
            fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
                let IpcRequest::Search(search) = request else {
                    return Err(GuiServiceError::transport("unexpected"));
                };
                assert!(
                    !search.query.contains("tag:") && !search.query.contains("content:"),
                    "local term leaked to IPC"
                );
                let generation = SnapshotGeneration::new(9);
                let (count, next) = match search.page.offset {
                    0 => (600, Some(600)),
                    600 => (601, None),
                    _ => panic!("unexpected offset"),
                };
                let rows = (search.page.offset..search.page.offset + count)
                    .map(|i| {
                        ffinder_query_engine::SearchResultRow::new(
                            ffinder_core_model::ItemId::new(i as u64 + 1),
                            format!("C:/d/f{i:04}.txt"),
                        )
                    })
                    .collect();
                Ok(IpcResponse::Search {
                    generation,
                    rows,
                    next_offset: next,
                    corrected: None,
                })
            }
        }
        let factory: ClientFactory = Arc::new(|| Box::new(PagedClient));
        let outcome = evaluate_tag_search(
            &host,
            Some(factory),
            "tag:\"Client Work\" ext:txt",
            &["Client Work".into()],
            "ext:txt",
            None,
            Vec::new(),
            Vec::new(),
            None,
            &AtomicBool::new(false),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap(),
        )
        .unwrap();
        assert_eq!(outcome.rows.len(), 1);
        assert_eq!(outcome.rows[0].path, "C:/d/f1200.txt");
        // Deleting a referenced tag blocks smart folder evaluation.
        let cat = host
            .tags(Some(cat.edit(TagAction::DeleteTag { tag_id })))
            .unwrap();
        assert!(cat.render_smart_folder(sf_id).is_err());

        // Simultaneous swap remap preserves each item's own identity.
        let cat = host
            .tags(Some(cat.edit(TagAction::CreateTag {
                name: "Alpha".into(),
                color: None,
            })))
            .unwrap();
        let cat = host
            .tags(Some(cat.edit(TagAction::CreateTag {
                name: "Beta".into(),
                color: None,
            })))
            .unwrap();
        let (alpha_id, beta_id) = (cat.tags[0].id, cat.tags[1].id);
        let cat = host
            .tags(Some(cat.edit(TagAction::Assign {
                path: r"C:\d\swap_a.txt".into(),
                stamp: make_stamp(10),
                tag_id: alpha_id,
            })))
            .unwrap();
        let _cat = host
            .tags(Some(cat.edit(TagAction::Assign {
                path: r"C:\d\swap_b.txt".into(),
                stamp: make_stamp(11),
                tag_id: beta_id,
            })))
            .unwrap();
        // Flip stamps at paths to simulate an already-completed swap.
        {
            let mut stamps = host.stamps.lock().unwrap();
            stamps.insert(r"C:\d\swap_a.txt".into(), Ok(make_stamp(11)));
            stamps.insert(r"C:\d\swap_b.txt".into(), Ok(make_stamp(10)));
        }
        let updated = remap_after_verified_changes(
            &host,
            &[
                (r"C:\d\swap_a.txt".into(), make_stamp(10)),
                (r"C:\d\swap_b.txt".into(), make_stamp(11)),
            ],
            &[
                (
                    r"C:\d\swap_a.txt".into(),
                    r"C:\d\swap_b.txt".into(),
                    make_stamp(10),
                ),
                (
                    r"C:\d\swap_b.txt".into(),
                    r"C:\d\swap_a.txt".into(),
                    make_stamp(11),
                ),
            ],
        )
        .unwrap()
        .unwrap();
        let b_bind = updated
            .bindings
            .iter()
            .find(|b| b.path == r"C:\d\swap_b.txt")
            .unwrap();
        let a_bind = updated
            .bindings
            .iter()
            .find(|b| b.path == r"C:\d\swap_a.txt")
            .unwrap();
        assert_eq!(b_bind.tag_ids, vec![alpha_id]);
        assert_eq!(a_bind.tag_ids, vec![beta_id]);
    }

    #[test]
    fn tags_dialog_fits_a_narrow_window() {
        for scale in [1.0, 1.5, 2.0] {
            let mut state = FFinderGuiState::new();
            state.search_text = "x".into();
            let mut app = FFinderGuiApp::with_state(
                StartupErrorClient {
                    error: GuiServiceError::transport("offline"),
                },
                state,
            );
            app.last_refresh_attempt = Some(std::time::Instant::now());
            app.file_actions = Some(Arc::new(FakeTagHost {
                catalog: Mutex::new(TagCatalog::default()),
                stamps: Mutex::new(HashMap::new()),
                fail_writes: false,
            }));
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 360.0),
                )),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            app.open_tags(vec![r"C:\a.txt".into()]);
            let mut nodes = std::collections::BTreeMap::new();
            for _ in 0..4 {
                if let Some(update) = ctx
                    .run(input.clone(), |ctx| app.render_frame(ctx))
                    .platform_output
                    .accesskit_update
                {
                    for (id, node) in update.nodes {
                        nodes.insert(id, node);
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            for label in ["Tags", "Close", "New tag name", "Create tag"] {
                let bounds = nodes
                    .values()
                    .find(|n| {
                        (n.label() == Some(label) || n.value() == Some(label))
                            && n.bounds().is_some()
                    })
                    .unwrap_or_else(|| panic!("missing {label} at scale {scale}"))
                    .bounds()
                    .unwrap();
                assert!(
                    bounds.x0 >= 0.0
                        && bounds.x1 <= 480.0
                        && bounds.y0 >= 0.0
                        && bounds.y1 <= 360.0,
                    "{label}: {bounds:?} at scale {scale}"
                );
            }
        }
    }
}
