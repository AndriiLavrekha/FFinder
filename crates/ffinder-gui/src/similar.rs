//! Similar photo review integrated with Disk space (ADR 0013, ADR 0016).
//!
//! Uses session-only 9x8 grayscale dHash fingerprints produced by the B3 Low-IL
//! restricted worker, non-chaining frozen representative grouping, a 0..=12
//! in-memory threshold slider, at most 32 cached `256 x 256` RGBA thumbnails
//! cleared on close, zero preselection, and a mandatory >= 1 unselected keeper
//! invariant before single-file Recycle Bin moves.

use super::theme::icon;
use super::*;
use std::collections::{HashSet, VecDeque};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::Duration;

pub(super) const MAX_SIMILAR_CANDIDATES: usize = 2_000;
pub(super) const MAX_COMPARISONS: usize = 1_999_000;
pub(super) const MAX_CACHED_THUMBS: usize = 32;
pub(super) const MAX_THRESHOLD: u32 = 12;
pub(super) const ASPECT_TOLERANCE: f64 = 1.25;
const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "bmp", "gif"];

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PhotoEntry {
    pub path: String,
    pub stamp: FileStamp,
    pub width: u32,
    pub height: u32,
    pub dhash: u64,
    pub uniform: bool,
    pub selected: bool,
}

impl PhotoEntry {
    pub(super) fn pixels(&self) -> u64 {
        u64::from(self.width).saturating_mul(u64::from(self.height))
    }

    fn aspect_ok(&self, other: &Self) -> bool {
        if self.height == 0 || other.height == 0 {
            return false;
        }
        let r1 = f64::from(self.width) / f64::from(self.height);
        let r2 = f64::from(other.width) / f64::from(other.height);
        if r1 <= 0.0 || r2 <= 0.0 {
            return false;
        }
        let ratio = if r1 >= r2 { r1 / r2 } else { r2 / r1 };
        ratio <= ASPECT_TOLERANCE
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct SimilarGroup {
    pub representative_idx: usize,
    /// Indices into `entries` (always includes `representative_idx`).
    pub member_indices: Vec<usize>,
    /// Index of the strictly highest-resolution member (suggestion only).
    pub best_resolution_idx: usize,
}

/// Deterministic, non-chaining grouping: sorts eligible photos stably, freezes
/// the first unassigned photo as the representative, and assigns each
/// remaining unassigned photo only if it matches the **representative itself**
/// (never chaining through a neighbor). Uniform images are excluded.
pub(super) fn group_similar(entries: &[PhotoEntry], threshold: u32) -> (Vec<SimilarGroup>, usize) {
    let thresh = threshold.min(MAX_THRESHOLD);
    let mut order: Vec<usize> = (0..entries.len())
        .filter(|&i| !entries[i].uniform)
        .collect();
    order.sort_by(|&a, &b| fold_name(&entries[a].path).cmp(&fold_name(&entries[b].path)));
    let mut assigned = vec![false; entries.len()];
    let mut groups = Vec::new();
    let mut comparisons = 0usize;
    for &rep in &order {
        if assigned[rep] {
            continue;
        }
        assigned[rep] = true;
        let mut members = vec![rep];
        for &cand in &order {
            if assigned[cand] {
                continue;
            }
            if comparisons >= MAX_COMPARISONS {
                break;
            }
            comparisons += 1;
            let dist = (entries[rep].dhash ^ entries[cand].dhash).count_ones();
            if dist <= thresh && entries[rep].aspect_ok(&entries[cand]) {
                assigned[cand] = true;
                members.push(cand);
            }
        }
        if members.len() >= 2 {
            let best = *members
                .iter()
                .max_by_key(|&&i| (entries[i].pixels(), entries[i].stamp.size))
                .unwrap_or(&rep);
            groups.push(SimilarGroup {
                representative_idx: rep,
                member_indices: members,
                best_resolution_idx: best,
            });
        }
    }
    (groups, comparisons)
}

#[derive(Default)]
pub(super) struct SimilarScan {
    pub entries: Vec<PhotoEntry>,
    pub thumbs: Vec<(String, [usize; 2], Vec<u8>)>,
    pub skipped_uniform: usize,
    pub skipped_errors: usize,
    pub skipped_dups: usize,
    pub warnings: Vec<String>,
}

fn scan_similar_photos(
    host: &dyn FileActions,
    folder: &str,
    root_exclusions: &[RootExclusions],
    cancel: &AtomicBool,
) -> SimilarScan {
    let mut out = SimilarScan::default();
    let mut parsed_roots = Vec::new();
    for group in root_exclusions {
        match ffinder_folder_index::parse_exclusions(&group.rules) {
            Ok(rules) => parsed_roots.push((windows_path(&group.root_path), rules)),
            Err(_) => {
                out.warnings
                    .push("Invalid exclusion rules; skipping photo scan.".into());
                return out;
            }
        }
    }
    let is_excluded = |candidate: &str| {
        let p = Path::new(candidate);
        parsed_roots.iter().any(|(root_p, rules)| {
            ffinder_folder_index::path_matches_exclusions(Path::new(root_p), p, rules)
        })
    };
    let mut seen_ids = HashSet::<(u64, [u8; 16])>::new();
    let mut stack = vec![windows_path(folder)];
    let mut candidates = Vec::new();
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            out.warnings.push("Similar photo scan cancelled.".into());
            return out;
        }
        if crate::cleanup::is_protected_path(&dir) || is_excluded(&dir) {
            continue;
        }
        let Ok(names) = host.list_verified_dir(&dir, None) else {
            out.skipped_errors += 1;
            continue;
        };
        for name in names {
            if candidates.len() >= MAX_SIMILAR_CANDIDATES {
                out.warnings
                    .push("Reached the 2,000-photo candidate limit.".into());
                stack.clear();
                break;
            }
            let path = format!("{}\\{name}", dir.trim_end_matches('\\'));
            if crate::cleanup::is_protected_path(&path) || is_excluded(&path) {
                continue;
            }
            let Ok(stamp) = host.inspect(&path) else {
                out.skipped_errors += 1;
                continue;
            };
            if stamp.directory {
                stack.push(path);
                continue;
            }
            let ext = Path::new(&path)
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            if !IMAGE_EXTS.contains(&ext.as_str()) {
                continue;
            }
            if stamp.volume == 0 || stamp.id == [0; 16] {
                out.skipped_errors += 1;
                continue;
            }
            if !seen_ids.insert((stamp.volume, stamp.id)) {
                out.skipped_dups += 1;
                continue;
            }
            candidates.push((path, stamp));
        }
    }
    let mut thumb_priority = Vec::<(String, bool, [usize; 2], Vec<u8>)>::new();
    for (path, stamp) in candidates {
        if cancel.load(Ordering::Relaxed) {
            out.warnings.push("Similar photo scan cancelled.".into());
            break;
        }
        match host.fingerprint_image(&path, Some(stamp), cancel) {
            Ok(fp) => {
                let entry = PhotoEntry {
                    path: path.clone(),
                    stamp,
                    width: fp.width,
                    height: fp.height,
                    dhash: fp.dhash,
                    uniform: fp.uniform,
                    selected: false, // Zero preselection!
                };
                let mut matched_idx = None;
                if !fp.uniform {
                    for (prev_i, prev) in out.entries.iter().enumerate() {
                        if !prev.uniform
                            && (prev.dhash ^ entry.dhash).count_ones() <= MAX_THRESHOLD
                            && prev.aspect_ok(&entry)
                        {
                            matched_idx = Some(prev_i);
                            break;
                        }
                    }
                }
                let is_grouped = matched_idx.is_some();
                if let Some(prev_i) = matched_idx
                    && let Some(prev_path) = out.entries.get(prev_i).map(|e| &e.path)
                    && let Some(slot) = thumb_priority.iter_mut().find(|t| &t.0 == prev_path)
                {
                    slot.1 = true;
                }
                if fp.uniform {
                    out.skipped_uniform += 1;
                }
                if is_grouped || thumb_priority.len() < MAX_CACHED_THUMBS {
                    if thumb_priority.len() >= MAX_CACHED_THUMBS
                        && let Some(evict) = thumb_priority.iter().position(|t| !t.1)
                    {
                        thumb_priority.remove(evict);
                    }
                    if thumb_priority.len() < MAX_CACHED_THUMBS {
                        thumb_priority.push((path, is_grouped, fp.thumb_size, fp.thumb_rgba));
                    }
                }
                out.entries.push(entry);
            }
            Err(_) => out.skipped_errors += 1,
        }
    }
    out.thumbs = thumb_priority
        .into_iter()
        .map(|(p, _, s, r)| (p, s, r))
        .collect();
    out
}

/// Validates and recycles a manually selected subset within one group while
/// strictly enforcing that at least one member remains unselected (keeper).
pub(super) fn recycle_selected_from_group(
    host: &dyn FileActions,
    entries: &[PhotoEntry],
    group: &SimilarGroup,
    root_exclusions: &[RootExclusions],
    cancel: &AtomicBool,
) -> Result<usize, String> {
    let selected: Vec<&PhotoEntry> = group
        .member_indices
        .iter()
        .map(|&i| &entries[i])
        .filter(|e| e.selected)
        .collect();
    if selected.is_empty() {
        return Err("Select at least one photo to move to the Recycle Bin.".into());
    }
    if selected.len() >= group.member_indices.len() {
        return Err("Keep at least one unselected photo in each group.".into());
    }
    for e in &selected {
        if crate::cleanup::is_protected_path(&e.path) {
            return Err("Protected system or FFinder paths cannot be recycled.".into());
        }
        for group_ex in root_exclusions {
            let rules = ffinder_folder_index::parse_exclusions(&group_ex.rules)
                .map_err(|_| "Invalid exclusion rules.".to_owned())?;
            if ffinder_folder_index::path_matches_exclusions(
                Path::new(&windows_path(&group_ex.root_path)),
                Path::new(&e.path),
                &rules,
            ) {
                return Err("Selected photo matches an active exclusion rule.".into());
            }
        }
    }
    let mut moved = 0usize;
    let mut moved_paths = HashSet::<String>::new();
    for entry in selected {
        if cancel.load(Ordering::Relaxed) {
            return Err(format!(
                "Cancelled after moving {moved} photo(s) to the Recycle Bin."
            ));
        }
        let mut remaining_keepers = 0usize;
        for &idx in &group.member_indices {
            let member = &entries[idx];
            if moved_paths.contains(&member.path) {
                continue;
            }
            let now = host.inspect(&member.path).map_err(|_| {
                "A group member is no longer accessible. Refresh review.".to_owned()
            })?;
            if now.directory
                || now.volume != member.stamp.volume
                || now.id != member.stamp.id
                || now.created != member.stamp.created
                || now.modified != member.stamp.modified
            {
                return Err("A photo in this group changed after review. Refresh first.".into());
            }
            if !member.selected {
                remaining_keepers += 1;
            }
        }
        if remaining_keepers == 0 {
            return Err("Keep at least one unselected photo in each group.".into());
        }
        let seen = Some((entry.stamp.volume, entry.stamp.id, entry.stamp.directory));
        host.recycle(&[(entry.path.clone(), seen)])?;
        moved_paths.insert(entry.path.clone());
        moved += 1;
    }
    Ok(moved)
}

type SimilarJob = (u64, Arc<AtomicBool>, Receiver<SimilarScan>);
type SimilarRecycleJob = (u64, Arc<AtomicBool>, Receiver<Result<usize, String>>);

#[derive(Default)]
pub(super) struct SimilarState {
    open: bool,
    generation: u64,
    folder: String,
    threshold: u32,
    entries: Vec<PhotoEntry>,
    groups: Vec<SimilarGroup>,
    comparisons: usize,
    skipped_uniform: usize,
    skipped_errors: usize,
    skipped_dups: usize,
    warnings: Vec<String>,
    thumb_cache: VecDeque<(String, egui::TextureHandle)>,
    pending_thumbs: Vec<(String, [usize; 2], Vec<u8>)>,
    job: Option<SimilarJob>,
    recycle_job: Option<SimilarRecycleJob>,
    confirm_group: Option<usize>,
    issue: Option<String>,
    notice: Option<String>,
}

impl SimilarState {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    fn clear_all(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some((_, cancel, _)) = self.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some((_, cancel, _)) = self.recycle_job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.entries.clear();
        self.groups.clear();
        self.pending_thumbs.clear();
        self.thumb_cache.clear();
        self.warnings.clear();
        self.confirm_group = None;
        self.comparisons = 0;
        self.skipped_uniform = 0;
        self.skipped_errors = 0;
        self.skipped_dups = 0;
    }

    fn regroup(&mut self) {
        for e in &mut self.entries {
            e.selected = false;
        }
        self.confirm_group = None;
        let (groups, comparisons) = group_similar(&self.entries, self.threshold);
        self.groups = groups;
        self.comparisons = comparisons;
    }
}

impl FFinderGuiApp {
    pub(super) fn open_similar(&mut self, initial_folder: Option<String>) {
        if self.file_actions.is_none() {
            self.state.last_action_issue = Some("Similar photos need Windows file actions.".into());
            return;
        }
        self.similar.clear_all();
        self.similar.open = true;
        self.similar.threshold = 6;
        self.similar.issue = None;
        self.similar.notice = None;
        if let Some(folder) = initial_folder {
            self.similar.folder = windows_path(&folder);
        }
    }

    pub(super) fn drive_similar(&mut self, ctx: &egui::Context) {
        if let Some((gen_id, _, rx)) = &self.similar.job {
            match rx.try_recv() {
                Ok(scan) => {
                    let matches = *gen_id == self.similar.generation;
                    self.similar.job = None;
                    if matches {
                        self.similar.entries = scan.entries;
                        self.similar.pending_thumbs = scan.thumbs;
                        self.similar.skipped_uniform = scan.skipped_uniform;
                        self.similar.skipped_errors = scan.skipped_errors;
                        self.similar.skipped_dups = scan.skipped_dups;
                        self.similar.warnings = scan.warnings;
                        self.similar.regroup();
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.similar.job = None;
                    self.similar.issue = Some("Similar photo scan stopped.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if let Some((gen_id, _, rx)) = &self.similar.recycle_job {
            match rx.try_recv() {
                Ok(res) => {
                    let matches = *gen_id == self.similar.generation;
                    self.similar.recycle_job = None;
                    if matches {
                        match res {
                            Ok(n) => {
                                self.similar.clear_all();
                                self.similar.notice = Some(format!(
                                    "Moved {n} photo(s) to the Recycle Bin. Rescan to review remaining photos."
                                ));
                            }
                            Err(err) => {
                                self.similar.clear_all();
                                self.similar.issue = Some(err);
                            }
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.similar.recycle_job = None;
                    self.similar.clear_all();
                    self.similar.issue = Some(
                        "Recycle operation stopped unexpectedly. Rescan before retrying.".into(),
                    );
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if !self.similar.open {
            return;
        }
        // Materialize up to MAX_CACHED_THUMBS thumbnails and discard raw buffers.
        for (path, size, rgba) in self.similar.pending_thumbs.drain(..) {
            if size[0] > 0 && size[1] > 0 && rgba.len() == size[0] * size[1] * 4 {
                if self.similar.thumb_cache.len() >= MAX_CACHED_THUMBS {
                    self.similar.thumb_cache.pop_front();
                }
                let img = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                let tex = ctx.load_texture(format!("sim-thumb-{path}"), img, Default::default());
                self.similar.thumb_cache.push_back((path, tex));
            }
        }
        let mut close = false;
        let mut start = false;
        let mut recycle_group: Option<usize> = None;
        let screen = ctx.screen_rect();
        let modal = egui::Modal::new(egui::Id::new("similar_photos_dialog")).show(ctx, |ui| {
            ui.set_width((screen.width() - 48.0).clamp(240.0, 720.0));
            ui.horizontal_wrapped(|ui| {
                accessible(ui.heading("Similar photos"), "Similar photos");
                close = ui.button("Close").clicked();
            });
            ui.weak("Scores are estimates, never certainty. Fingerprints and up to 32 thumbnails stay in memory and clear on close.");
            egui::ScrollArea::vertical()
                .id_salt("similar_body")
                .max_height((screen.height() - 120.0).max(80.0))
                .min_scrolled_height((screen.height() - 120.0).max(80.0))
                .show(ui, |ui| {
                    if let Some(issue) = &self.similar.issue {
                        ui.colored_label(ui.visuals().error_fg_color, issue);
                    }
                    if let Some(notice) = &self.similar.notice {
                        ui.label(notice);
                    }
                    if let Some(g_idx) = self.similar.confirm_group
                        && let Some(group) = self.similar.groups.get(g_idx)
                    {
                        let count = group
                            .member_indices
                            .iter()
                            .filter(|&&i| self.similar.entries[i].selected)
                            .count();
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!(
                                "Move {count} selected photo(s) to the Recycle Bin? At least one stays. Note: Windows takes a path, so a replacement right after the check cannot be blocked."
                            ),
                        );
                        ui.horizontal(|ui| {
                            let cancel_btn = ui.button("Cancel");
                            cancel_btn.request_focus();
                            if cancel_btn.clicked() {
                                self.similar.confirm_group = None;
                            }
                            if ui.button("Move to Recycle Bin").clicked() {
                                recycle_group = Some(g_idx);
                                self.similar.confirm_group = None;
                            }
                        });
                        return;
                    }
                    let busy = self.similar.job.is_some() || self.similar.recycle_job.is_some();
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.similar.folder)
                                        .hint_text(r"C:\Pictures")
                                        .desired_width(200.0),
                                ),
                                "Photos folder",
                            );
                            if ui
                                .add_enabled(
                                    !self.similar.folder.trim().is_empty(),
                                    egui::Button::new("Scan photos"),
                                )
                                .clicked()
                            {
                                start = true;
                            }
                        });
                        let old_t = self.similar.threshold;
                        ui.add(
                            egui::Slider::new(&mut self.similar.threshold, 0..=MAX_THRESHOLD)
                                .text("Max differing bits"),
                        );
                        if self.similar.threshold != old_t && !self.similar.entries.is_empty() {
                            self.similar.regroup();
                        }
                    });
                    if busy {
                        let label = if self.similar.recycle_job.is_some() {
                            "Cancel recycle"
                        } else {
                            "Cancel scan"
                        };
                        ui.horizontal(|ui| {
                            ui.spinner();
                            if ui.button(label).clicked() {
                                if let Some((_, cancel, _)) = &self.similar.job {
                                    cancel.store(true, Ordering::Relaxed);
                                }
                                if let Some((_, cancel, _)) = &self.similar.recycle_job {
                                    cancel.store(true, Ordering::Relaxed);
                                }
                                self.similar.notice = Some("Cancellation requested.".into());
                            }
                        });
                    }
                    for w in &self.similar.warnings {
                        ui.colored_label(ui.visuals().warn_fg_color, w);
                    }
                    ui.weak(format!(
                        "{} group(s) · {} compared · {} uniform skipped · {} unreadable · {} hard-link dupes skipped",
                        self.similar.groups.len(),
                        self.similar.comparisons,
                        self.similar.skipped_uniform,
                        self.similar.skipped_errors,
                        self.similar.skipped_dups,
                    ));
                    for (g_idx, group) in self.similar.groups.clone().into_iter().enumerate() {
                        ui.separator();
                        let sel_count = group
                            .member_indices
                            .iter()
                            .filter(|&&i| self.similar.entries[i].selected)
                            .count();
                        let can_recycle =
                            sel_count > 0 && sel_count < group.member_indices.len() && !busy;
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!(
                                "Group {} ({} items)",
                                g_idx + 1,
                                group.member_indices.len()
                            ));
                            if ui
                                .add_enabled(can_recycle, egui::Button::new("Recycle selected…"))
                                .clicked()
                            {
                                self.similar.confirm_group = Some(g_idx);
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            for idx in group.member_indices {
                                let entry = &mut self.similar.entries[idx];
                                ui.group(|ui| {
                                    ui.set_max_width(180.0);
                                    if let Some((_, tex)) = self
                                        .similar
                                        .thumb_cache
                                        .iter()
                                        .find(|(p, _)| p == &entry.path)
                                    {
                                        ui.image((tex.id(), egui::vec2(72.0, 72.0)));
                                    }
                                    ui.horizontal_wrapped(|ui| {
                                        ui.add_enabled(!busy, egui::Checkbox::new(&mut entry.selected, ""));
                                        ui.weak(format!("{}×{}", entry.width, entry.height));
                                        if idx == group.best_resolution_idx {
                                            ui.weak("(best)");
                                        }
                                    });
                                    ui.add(
                                        egui::Label::new(crate::archives::escape_member_display(
                                            &entry.path,
                                        ))
                                        .wrap(),
                                    );
                                });
                            }
                        });
                    }
                });
        });
        if close || modal.should_close() {
            self.similar.clear_all();
            self.similar.open = false;
            return;
        }
        if let Some(g_idx) = recycle_group
            && let Some(host) = self.file_actions.clone()
            && let Some(group) = self.similar.groups.get(g_idx).cloned()
        {
            let entries = self.similar.entries.clone();
            let folder = self.similar.folder.clone();
            let covering: Vec<(String, String)> = self
                .state
                .folder_roots
                .iter()
                .filter(|r| {
                    space::is_inside(&folder, &r.path) || space::is_inside(&r.path, &folder)
                })
                .map(|r| (r.id.clone(), r.path.clone()))
                .collect();
            let factory = (!covering.is_empty()).then(|| self.client_factory.clone());
            let gen_id = self.similar.generation;
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("similar-recycle".into())
                .spawn(move || {
                    let (exclusions, warnings) =
                        rename::fetch_root_exclusions(factory, &covering, &flag);
                    let res = if !warnings.is_empty() {
                        Err("Indexed exclusions could not be loaded; nothing was moved.".into())
                    } else {
                        recycle_selected_from_group(&*host, &entries, &group, &exclusions, &flag)
                    };
                    let _ = tx.send(res);
                })
                .is_ok()
            {
                self.similar.recycle_job = Some((gen_id, cancel, rx));
            }
        }
        if start && let Some(host) = self.file_actions.clone() {
            let folder = self.similar.folder.clone();
            let covering: Vec<(String, String)> = self
                .state
                .folder_roots
                .iter()
                .filter(|r| {
                    space::is_inside(&folder, &r.path) || space::is_inside(&r.path, &folder)
                })
                .map(|r| (r.id.clone(), r.path.clone()))
                .collect();
            let factory = (!covering.is_empty()).then(|| self.client_factory.clone());
            self.similar.clear_all();
            let gen_id = self.similar.generation;
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("similar-scan".into())
                .spawn(move || {
                    let (exclusions, mut warnings) =
                        rename::fetch_root_exclusions(factory, &covering, &flag);
                    let mut scan = if !warnings.is_empty() {
                        SimilarScan::default()
                    } else {
                        scan_similar_photos(&*host, &folder, &exclusions, &flag)
                    };
                    scan.warnings.append(&mut warnings);
                    let _ = tx.send(scan);
                })
                .is_ok()
            {
                self.similar.job = Some((gen_id, cancel, rx));
            }
        }
        let _ = icon::PREVIEW;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn photo(path: &str, id: u8, w: u32, h: u32, dhash: u64, uniform: bool) -> PhotoEntry {
        PhotoEntry {
            path: path.into(),
            stamp: FileStamp {
                volume: 1,
                id: [id; 16],
                created: 10,
                modified: 20,
                size: 1000,
                directory: false,
            },
            width: w,
            height: h,
            dhash,
            uniform,
            selected: false,
        }
    }

    #[test]
    fn neighbors_do_not_chain_across_a_group() {
        // A has dhash 0, B has 4 bits set (dist(A,B)=4 <= 6), C has 8 bits set
        // (dist(B,C)=4 <= 6, dist(A,C)=8 > 6). C must NOT chain into A's group!
        let a = photo(r"C:\p\a.png", 1, 1000, 1000, 0b0000_0000, false);
        let b = photo(r"C:\p\b.png", 2, 1000, 1000, 0b0000_1111, false);
        let c = photo(r"C:\p\c.png", 3, 1000, 1000, 0b1111_1111, false);
        let (groups, comps) = group_similar(&[a, b, c], 6);
        assert!(comps <= MAX_COMPARISONS);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].member_indices, vec![0, 1]);
        // Slider adjustment in memory at threshold 8 includes all three without rereading.
        let (wider, _) = group_similar(
            &[
                photo(r"C:\p\a.png", 1, 1000, 1000, 0b0000_0000, false),
                photo(r"C:\p\b.png", 2, 1000, 1000, 0b0000_1111, false),
                photo(r"C:\p\c.png", 3, 1000, 1000, 0b1111_1111, false),
            ],
            8,
        );
        assert_eq!(wider[0].member_indices, vec![0, 1, 2]);
    }

    #[test]
    fn distinct_images_start_unmarked() {
        struct FakePhotoHost {
            stamps: Mutex<std::collections::HashMap<String, FileStamp>>,
            recycled: Mutex<Vec<String>>,
        }
        impl FileActions for FakePhotoHost {
            fn copy(&self, _: &[String]) -> Result<(), String> {
                Ok(())
            }
            fn drag(&self, _: &[String]) -> Result<(), String> {
                Ok(())
            }
            fn seen(&self, path: &str) -> Result<crate::Seen, String> {
                let s = self.inspect(path)?;
                Ok(Some((s.volume, s.id, s.directory)))
            }
            fn recycle(&self, items: &[(String, crate::Seen)]) -> Result<(), String> {
                for (p, _) in items {
                    self.recycled.lock().unwrap().push(p.clone());
                }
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
                    .copied()
                    .ok_or_else(|| "missing".into())
            }
        }
        // Uniform images never auto-group.
        let u1 = photo(r"C:\p\u1.png", 1, 100, 100, 0, true);
        let u2 = photo(r"C:\p\u2.png", 2, 100, 100, 0, true);
        assert!(group_similar(&[u1, u2], 12).0.is_empty());

        // Aspect ratio mismatch (> 1.25x) blocks grouping even with identical dhash.
        let wide = photo(r"C:\p\wide.png", 3, 400, 100, 0, false);
        let tall = photo(r"C:\p\tall.png", 4, 100, 400, 0, false);
        assert!(group_similar(&[wide, tall], 12).0.is_empty());

        // Keeper invariant refuses recycling all members; allows leaving one keeper.
        let mut entries = [
            photo(r"C:\p\a.png", 10, 2000, 1000, 0, false),
            photo(r"C:\p\b.png", 11, 1000, 500, 0, false),
        ];
        assert!(entries.iter().all(|e| !e.selected));
        let (groups, _) = group_similar(&entries, 6);
        assert_eq!(groups[0].best_resolution_idx, 0);
        let host = FakePhotoHost {
            stamps: Mutex::new(std::collections::HashMap::from([
                (r"C:\p\a.png".into(), entries[0].stamp),
                (r"C:\p\b.png".into(), entries[1].stamp),
            ])),
            recycled: Mutex::new(Vec::new()),
        };
        entries[0].selected = true;
        entries[1].selected = true;
        assert!(
            recycle_selected_from_group(&host, &entries, &groups[0], &[], &AtomicBool::new(false))
                .is_err()
        );
        entries[0].selected = false;
        assert_eq!(
            recycle_selected_from_group(&host, &entries, &groups[0], &[], &AtomicBool::new(false))
                .unwrap(),
            1
        );
        assert_eq!(host.recycled.lock().unwrap().as_slice(), &[r"C:\p\b.png"]);
    }

    #[test]
    fn scan_skips_hard_links_errors_and_honors_cancel() {
        struct ScanHost;
        impl FileActions for ScanHost {
            fn list_verified_dir(
                &self,
                _: &str,
                _: Option<FileStamp>,
            ) -> Result<Vec<String>, String> {
                Ok(vec![
                    "a.png".into(),
                    "a_link.png".into(),
                    "corrupt.jpg".into(),
                    "missing.png".into(),
                    "note.txt".into(),
                ])
            }
            fn inspect(&self, path: &str) -> Result<FileStamp, String> {
                let id = if path.ends_with("a.png") || path.ends_with("a_link.png") {
                    1
                } else if path.ends_with("corrupt.jpg") {
                    2
                } else if path.ends_with("note.txt") {
                    3
                } else {
                    return Err("missing".into());
                };
                Ok(FileStamp {
                    volume: 7,
                    id: [id; 16],
                    created: 10,
                    modified: 20,
                    size: 100,
                    directory: false,
                })
            }
            fn fingerprint_image(
                &self,
                path: &str,
                _: Option<FileStamp>,
                _: &AtomicBool,
            ) -> Result<ImageFingerprint, String> {
                if path.ends_with("corrupt.jpg") {
                    return Err("corrupt".into());
                }
                Ok(ImageFingerprint {
                    width: 64,
                    height: 64,
                    dhash: 0xAA,
                    uniform: false,
                    thumb_size: [2, 2],
                    thumb_rgba: vec![255; 16],
                })
            }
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
        }
        let scan = scan_similar_photos(&ScanHost, r"C:\pics", &[], &AtomicBool::new(false));
        assert_eq!(scan.entries.len(), 1);
        assert_eq!(scan.skipped_dups, 1);
        assert_eq!(scan.skipped_errors, 2); // missing + corrupt
        assert_eq!(scan.thumbs.len(), 1);
        let cancelled = AtomicBool::new(true);
        let aborted = scan_similar_photos(&ScanHost, r"C:\pics", &[], &cancelled);
        assert!(aborted.entries.is_empty());
        assert!(!aborted.warnings.is_empty());
    }

    #[test]
    fn similar_dialog_fits_a_narrow_window() {
        for scale in [1.0, 1.5, 2.0] {
            let mut app = FFinderGuiApp::with_state(
                StartupErrorClient {
                    error: GuiServiceError::transport("offline"),
                },
                FFinderGuiState::new(),
            );
            app.last_refresh_attempt = Some(std::time::Instant::now());
            struct DummyHost;
            impl FileActions for DummyHost {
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
            }
            app.file_actions = Some(Arc::new(DummyHost));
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
            app.open_similar(Some(r"C:\Pictures".into()));
            let mut nodes = std::collections::BTreeMap::new();
            for _ in 0..3 {
                if let Some(update) = ctx
                    .run(input.clone(), |ctx| app.render_frame(ctx))
                    .platform_output
                    .accesskit_update
                {
                    for (id, node) in update.nodes {
                        nodes.insert(id, node);
                    }
                }
            }
            for label in ["Similar photos", "Close", "Photos folder", "Scan photos"] {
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
