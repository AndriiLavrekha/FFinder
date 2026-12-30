//! Six-card cleanup suggestions integrated with Disk space (ADR 0012, ADR 0016).
//!
//! Empty folders and build directories are strictly **Reveal-only**. Only
//! individually selected regular files may be moved to the Recycle Bin, one
//! file at a time, after Cancel-focused confirmation and live revalidation.
//! Discloses the residual check-to-shell race honestly.

use super::theme::icon;
use super::*;
use std::collections::{BTreeMap, HashSet};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::Duration;

pub(super) const TEMP_MIN_BYTES: u64 = 100 * 1_000_000;
pub(super) const STALE_DAYS: u64 = 90;
const FILETIME_UNIX_EPOCH: u64 = 116_444_736_000_000_000;
const BUILD_DIR_NAMES: &[&str] = &["target", "bin", "obj"];
const INSTALLER_EXTS: &[&str] = &["msi", "msix", "appx", "msu"];
const TEMP_EXTS: &[&str] = &["tmp", "temp"];
const MAX_SCAN_ENTRIES: usize = 50_000;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub(super) enum CleanupCard {
    #[default]
    EmptyFolders,
    BrokenShortcuts,
    LargeTemp,
    OldInstallers,
    OlderDownloads,
    BuildDirs,
}

impl CleanupCard {
    pub(super) const ALL: [Self; 6] = [
        Self::EmptyFolders,
        Self::BrokenShortcuts,
        Self::LargeTemp,
        Self::OldInstallers,
        Self::OlderDownloads,
        Self::BuildDirs,
    ];

    fn title(self) -> &'static str {
        match self {
            Self::EmptyFolders => "Empty folders",
            Self::BrokenShortcuts => "Broken shortcuts",
            Self::LargeTemp => "Large temporary files (>= 100 MB)",
            Self::OldInstallers => "Old installers (>= 90 days)",
            Self::OlderDownloads => "Older downloads (>= 90 days)",
            Self::BuildDirs => "Build directories (target/bin/obj)",
        }
    }

    fn warning(self) -> &'static str {
        match self {
            Self::EmptyFolders => "Inspection only (Reveal). Never deletes folders automatically.",
            Self::BrokenShortcuts => {
                "Only the .lnk file itself is eligible; targets are never touched. Network and shell shortcuts stay unverified."
            }
            Self::LargeTemp => "Check that no open program still uses these temporary files.",
            Self::OldInstallers => "Keep installers you may need to repair or uninstall software.",
            Self::OlderDownloads => {
                "Uses only the explicit Downloads folder you enter (path substrings are never trusted as proof)."
            }
            Self::BuildDirs => {
                "Inspection only (Reveal). May hold local artifacts or repositories; rebuilding takes time and bandwidth."
            }
        }
    }

    fn allows_recycle(self) -> bool {
        !matches!(self, Self::EmptyFolders | Self::BuildDirs)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct CleanupItem {
    pub card: CleanupCard,
    pub path: String,
    pub stamp: FileStamp,
    pub detail: String,
    pub selected: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct CleanupScan {
    pub items: Vec<CleanupItem>,
    pub unverified: BTreeMap<CleanupCard, usize>,
    pub category_bytes: BTreeMap<CleanupCard, u64>,
    pub warnings: Vec<String>,
}

pub(super) fn is_protected_path(path: &str) -> bool {
    let folded = fold_name(&windows_path(path));
    let parts: Vec<&str> = folded.split('\\').collect();
    if parts.len() <= 2 && folded.ends_with('\\') {
        return true;
    }
    if let Some(root_child) = parts.get(1)
        && matches!(
            *root_child,
            "WINDOWS"
                | "PROGRAM FILES"
                | "PROGRAM FILES (X86)"
                | "PROGRAMDATA"
                | "WINDOWSAPPS"
                | "SYSTEM VOLUME INFORMATION"
                | "$RECYCLE.BIN"
        )
    {
        return true;
    }
    #[cfg(windows)]
    if let Some(local) = dirs::data_local_dir() {
        for dir in [local.join("FFinder"), local.join(r"Programs\FFinder")] {
            let p = fold_name(&windows_path(&dir.to_string_lossy()));
            if folded == p || folded.starts_with(&format!("{p}\\")) {
                return true;
            }
        }
    }
    false
}

fn is_older_than_days(modified_filetime: u64, today: chrono::NaiveDate, days: u64) -> bool {
    let Some(unix_ns) = modified_filetime.checked_sub(FILETIME_UNIX_EPOCH) else {
        return false;
    };
    let secs = (unix_ns / 10_000_000) as i64;
    let Some(dt) = chrono::DateTime::from_timestamp(secs, 0) else {
        return false;
    };
    let Some(cutoff) = today.checked_sub_days(chrono::Days::new(days)) else {
        return false;
    };
    dt.date_naive() < cutoff
}

/// Returns `Ok(true)` strictly when the directory is verified non-reparse,
/// readable, and completely empty (including hidden files). Returns `Ok(false)`
/// for non-empty dirs and `Err` for denied/reparse/unreadable/excluded dirs.
#[cfg(test)]
pub(super) fn is_verified_empty_dir(
    host: &dyn FileActions,
    root: &Path,
    path: &str,
    exclusions: &[ffinder_folder_index::FolderRule],
) -> Result<bool, &'static str> {
    if ffinder_folder_index::path_matches_exclusions(root, Path::new(path), exclusions) {
        return Err("excluded");
    }
    let stamp = host.inspect(path).map_err(|_| "inaccessible")?;
    if !stamp.directory {
        return Err("not a folder");
    }
    let names = host
        .list_verified_dir(path, Some(stamp))
        .map_err(|_| "unreadable")?;
    Ok(names.is_empty())
}

fn same_identity(a: FileStamp, b: FileStamp) -> bool {
    a.volume == b.volume && a.id == b.id && a.created == b.created && a.directory == b.directory
}

fn file_ext(path: &str) -> String {
    Path::new(path)
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}

fn is_under_root(path: &str, root: &str) -> bool {
    let p = fold_name(&windows_path(path));
    let r = fold_name(&windows_path(root));
    let r = r.trim_end_matches('\\');
    p.starts_with(&format!("{r}\\"))
}

/// Evaluates cleanup suggestions strictly within explicitly chosen local roots.
#[allow(clippy::too_many_arguments)]
pub(super) fn scan_cleanup(
    host: &dyn FileActions,
    scope_root: &str,
    downloads_root: Option<&str>,
    project_roots: &[String],
    root_exclusions: &[RootExclusions],
    today: chrono::NaiveDate,
    cancel: &AtomicBool,
) -> CleanupScan {
    let mut scan = CleanupScan::default();
    let mut parsed_roots = Vec::new();
    for group in root_exclusions {
        match ffinder_folder_index::parse_exclusions(&group.rules) {
            Ok(rules) => parsed_roots.push((windows_path(&group.root_path), rules)),
            Err(_) => {
                scan.warnings
                    .push("Invalid exclusion rules; skipping cleanup scan.".into());
                return scan;
            }
        }
    }
    let is_excluded = |candidate: &str| {
        let p = Path::new(candidate);
        parsed_roots.iter().any(|(root_p, rules)| {
            ffinder_folder_index::path_matches_exclusions(Path::new(root_p), p, rules)
        })
    };
    let root_norm = windows_path(scope_root);
    let mut seen_by_card = BTreeMap::<CleanupCard, HashSet<(u64, [u8; 16])>>::new();
    let mut stack = vec![(root_norm.clone(), 0usize)];
    let mut visited = 0usize;
    let mut reported_dirs = Vec::<String>::new();

    'outer: while let Some((dir, depth)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            scan.warnings.push("Cleanup scan cancelled.".into());
            break;
        }
        if depth > 64 {
            *scan
                .unverified
                .entry(CleanupCard::EmptyFolders)
                .or_insert(0) += 1;
            scan.warnings.push("Depth limit (64) reached.".into());
            continue;
        }
        if is_excluded(&dir) {
            *scan
                .unverified
                .entry(CleanupCard::EmptyFolders)
                .or_insert(0) += 1;
            continue;
        }
        if is_protected_path(&dir) {
            continue;
        }
        let Ok(dir_stamp) = host.inspect(&dir) else {
            *scan
                .unverified
                .entry(CleanupCard::EmptyFolders)
                .or_insert(0) += 1;
            continue;
        };
        if !dir_stamp.directory {
            continue;
        }
        let Ok(names) = host.list_verified_dir(&dir, Some(dir_stamp)) else {
            *scan
                .unverified
                .entry(CleanupCard::EmptyFolders)
                .or_insert(0) += 1;
            continue;
        };
        if names.is_empty() && fold_name(&dir) != fold_name(&root_norm) {
            scan.items.push(CleanupItem {
                card: CleanupCard::EmptyFolders,
                path: dir,
                stamp: dir_stamp,
                detail: "Verified empty folder (Reveal-only).".into(),
                selected: false,
            });
            continue;
        }
        for name in names {
            if cancel.load(Ordering::Relaxed) {
                scan.warnings.push("Cleanup scan cancelled.".into());
                break 'outer;
            }
            visited += 1;
            if visited > MAX_SCAN_ENTRIES {
                scan.warnings
                    .push("Cleanup scan limit (50,000 entries) reached.".into());
                break 'outer;
            }
            let child = format!("{}\\{name}", dir.trim_end_matches('\\'));
            if is_protected_path(&child) || is_excluded(&child) {
                continue;
            }
            let Ok(stamp) = host.inspect(&child) else {
                *scan
                    .unverified
                    .entry(CleanupCard::EmptyFolders)
                    .or_insert(0) += 1;
                continue;
            };
            if stamp.directory {
                let leaf = name.to_ascii_lowercase();
                let in_project = project_roots
                    .iter()
                    .any(|pr| is_under_root(&child, pr.trim()));
                if in_project && BUILD_DIR_NAMES.contains(&leaf.as_str()) {
                    // Avoid double counting nested ancestor/descendant build dirs.
                    let nested = reported_dirs
                        .iter()
                        .any(|parent| is_under_root(&child, parent));
                    if !nested {
                        reported_dirs.push(child.clone());
                        scan.items.push(CleanupItem {
                            card: CleanupCard::BuildDirs,
                            path: child,
                            stamp,
                            detail: "Build folder inside selected project root (Reveal-only)."
                                .into(),
                            selected: false,
                        });
                    }
                    continue;
                }
                stack.push((child, depth + 1));
                continue;
            }
            let ext = file_ext(&child);
            if ext == "lnk" {
                match host.inspect_shortcut(&child, Some(stamp), cancel) {
                    Ok(ShortcutStatus::BrokenLocal { target }) => {
                        let id = (stamp.volume, stamp.id);
                        if seen_by_card
                            .entry(CleanupCard::BrokenShortcuts)
                            .or_default()
                            .insert(id)
                        {
                            *scan
                                .category_bytes
                                .entry(CleanupCard::BrokenShortcuts)
                                .or_insert(0) += stamp.size;
                        }
                        scan.items.push(CleanupItem {
                            card: CleanupCard::BrokenShortcuts,
                            path: child,
                            stamp,
                            detail: format!(
                                "Missing local target: {}",
                                crate::archives::escape_member_display(&target)
                            ),
                            selected: false,
                        });
                    }
                    Ok(ShortcutStatus::ValidLocal { .. }) => {}
                    Ok(ShortcutStatus::Unverifiable { .. }) | Err(_) => {
                        *scan
                            .unverified
                            .entry(CleanupCard::BrokenShortcuts)
                            .or_insert(0) += 1;
                    }
                }
                continue;
            }
            if TEMP_EXTS.contains(&ext.as_str()) && stamp.size >= TEMP_MIN_BYTES {
                let id = (stamp.volume, stamp.id);
                if seen_by_card
                    .entry(CleanupCard::LargeTemp)
                    .or_default()
                    .insert(id)
                {
                    *scan
                        .category_bytes
                        .entry(CleanupCard::LargeTemp)
                        .or_insert(0) += stamp.size;
                }
                scan.items.push(CleanupItem {
                    card: CleanupCard::LargeTemp,
                    path: child.clone(),
                    stamp,
                    detail: format!("Temporary file ({})", size_text(stamp.size)),
                    selected: false,
                });
            }
            if INSTALLER_EXTS.contains(&ext.as_str())
                && is_older_than_days(stamp.modified, today, STALE_DAYS)
            {
                let id = (stamp.volume, stamp.id);
                if seen_by_card
                    .entry(CleanupCard::OldInstallers)
                    .or_default()
                    .insert(id)
                {
                    *scan
                        .category_bytes
                        .entry(CleanupCard::OldInstallers)
                        .or_insert(0) += stamp.size;
                }
                scan.items.push(CleanupItem {
                    card: CleanupCard::OldInstallers,
                    path: child.clone(),
                    stamp,
                    detail: format!("Installer older than 90 days ({})", size_text(stamp.size)),
                    selected: false,
                });
            }
            if let Some(dl_root) = downloads_root.filter(|s| !s.trim().is_empty())
                && is_under_root(&child, dl_root)
                && is_older_than_days(stamp.modified, today, STALE_DAYS)
            {
                let id = (stamp.volume, stamp.id);
                if seen_by_card
                    .entry(CleanupCard::OlderDownloads)
                    .or_default()
                    .insert(id)
                {
                    *scan
                        .category_bytes
                        .entry(CleanupCard::OlderDownloads)
                        .or_insert(0) += stamp.size;
                }
                scan.items.push(CleanupItem {
                    card: CleanupCard::OlderDownloads,
                    path: child,
                    stamp,
                    detail: format!(
                        "In reviewed Downloads root, older than 90 days ({})",
                        size_text(stamp.size)
                    ),
                    selected: false,
                });
            }
        }
    }
    scan
}

/// Revalidates one regular-file cleanup candidate against its identity, active
/// rule, protection status, and exclusions, then recycles that single file via
/// ADR 0012. Stops immediately on any failure (never permanently deletes).
pub(super) fn recycle_single_cleanup_item(
    host: &dyn FileActions,
    item: &CleanupItem,
    scope_root: &str,
    downloads_root: Option<&str>,
    root_exclusions: &[RootExclusions],
    today: chrono::NaiveDate,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if !item.card.allows_recycle() {
        return Err("Empty folders and build directories are Reveal-only.".into());
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Cleanup cancelled.".into());
    }
    if !is_under_root(&item.path, scope_root) {
        return Err("Item is outside the reviewed cleanup folder.".into());
    }
    if is_protected_path(&item.path) {
        return Err("Protected system or FFinder paths cannot be recycled.".into());
    }
    for group in root_exclusions {
        let rules = ffinder_folder_index::parse_exclusions(&group.rules)
            .map_err(|_| "Invalid exclusion rules.".to_owned())?;
        if ffinder_folder_index::path_matches_exclusions(
            Path::new(&windows_path(&group.root_path)),
            Path::new(&item.path),
            &rules,
        ) {
            return Err("Item matches an active exclusion rule.".into());
        }
    }
    let current = host
        .inspect(&item.path)
        .map_err(|_| "Item is no longer accessible.".to_owned())?;
    if current.directory
        || !same_identity(current, item.stamp)
        || current.modified != item.stamp.modified
    {
        return Err("Item changed after review. Refresh cleanup suggestions.".into());
    }
    let ext = file_ext(&item.path);
    let still_matches = match item.card {
        CleanupCard::BrokenShortcuts => {
            ext == "lnk"
                && matches!(
                    host.inspect_shortcut(&item.path, Some(current), cancel),
                    Ok(ShortcutStatus::BrokenLocal { .. })
                )
        }
        CleanupCard::LargeTemp => {
            TEMP_EXTS.contains(&ext.as_str()) && current.size >= TEMP_MIN_BYTES
        }
        CleanupCard::OldInstallers => {
            INSTALLER_EXTS.contains(&ext.as_str())
                && is_older_than_days(current.modified, today, STALE_DAYS)
        }
        CleanupCard::OlderDownloads => {
            downloads_root.is_some_and(|dl| !dl.trim().is_empty() && is_under_root(&item.path, dl))
                && is_older_than_days(current.modified, today, STALE_DAYS)
        }
        CleanupCard::EmptyFolders | CleanupCard::BuildDirs => false,
    };
    if !still_matches {
        return Err("Item no longer matches the cleanup rule. Refresh review.".into());
    }
    let seen = Some((item.stamp.volume, item.stamp.id, item.stamp.directory));
    host.recycle(&[(item.path.clone(), seen)])
}

type CleanupJob = (u64, Arc<AtomicBool>, Receiver<CleanupScan>);
type RecycleJob = (u64, Arc<AtomicBool>, Receiver<(usize, Option<String>)>);

#[derive(Default)]
pub(super) struct CleanupState {
    open: bool,
    generation: u64,
    scope_root: String,
    downloads_root: String,
    project_roots: String,
    active_card: CleanupCard,
    scan: Option<CleanupScan>,
    job: Option<CleanupJob>,
    recycle_job: Option<RecycleJob>,
    confirming: Option<Vec<CleanupItem>>,
    issue: Option<String>,
    notice: Option<String>,
}

impl CleanupState {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    fn invalidate(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some((_, cancel, _)) = self.job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some((_, cancel, _)) = self.recycle_job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.scan = None;
        self.confirming = None;
    }
}

impl FFinderGuiApp {
    pub(super) fn open_cleanup(&mut self, initial_root: Option<String>) {
        if self.file_actions.is_none() {
            self.state.last_action_issue = Some("Cleanup needs Windows file actions.".into());
            return;
        }
        self.cleanup.invalidate();
        self.cleanup.open = true;
        self.cleanup.active_card = CleanupCard::EmptyFolders;
        self.cleanup.issue = None;
        self.cleanup.notice = None;
        if let Some(root) = initial_root {
            self.cleanup.scope_root = windows_path(&root);
        }
    }

    pub(super) fn drive_cleanup(&mut self, ctx: &egui::Context) {
        if let Some((gen_id, _, rx)) = &self.cleanup.job {
            match rx.try_recv() {
                Ok(scan) => {
                    let matches = *gen_id == self.cleanup.generation;
                    self.cleanup.job = None;
                    if matches {
                        self.cleanup.scan = Some(scan);
                        self.cleanup.issue = None;
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.cleanup.job = None;
                    self.cleanup.issue = Some("Cleanup scan stopped.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if let Some((gen_id, _, rx)) = &self.cleanup.recycle_job {
            match rx.try_recv() {
                Ok((count, err)) => {
                    let matches = *gen_id == self.cleanup.generation;
                    self.cleanup.recycle_job = None;
                    if matches {
                        self.cleanup.scan = None;
                        if let Some(err) = err {
                            self.cleanup.issue = Some(format!(
                                "Moved {count} file(s) to Recycle Bin before stopping: {err}. Refresh before retrying."
                            ));
                        } else {
                            self.cleanup.notice =
                                Some(format!("Moved {count} file(s) to the Recycle Bin."));
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.cleanup.recycle_job = None;
                    self.cleanup.scan = None;
                    self.cleanup.issue =
                        Some("Recycle batch stopped unexpectedly. Refresh before retrying.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if !self.cleanup.open {
            return;
        }
        let mut close = false;
        let mut start_scan = false;
        let mut reveal_path: Option<String> = None;
        let mut request_confirm: Option<Vec<CleanupItem>> = None;
        let mut confirmed_recycle: Option<Vec<CleanupItem>> = None;
        let screen = ctx.screen_rect();
        let modal = egui::Modal::new(egui::Id::new("cleanup_dialog")).show(ctx, |ui| {
            ui.set_width((screen.width() - 48.0).clamp(240.0, 720.0));
            ui.horizontal_wrapped(|ui| {
                accessible(ui.heading("Cleanup suggestions"), "Cleanup suggestions");
                close = ui.button("Close").clicked();
            });
            egui::ScrollArea::vertical()
                .id_salt("cleanup_body")
                .max_height((screen.height() - 120.0).max(80.0))
                .min_scrolled_height((screen.height() - 120.0).max(80.0))
                .show(ui, |ui| {
                    if let Some(issue) = &self.cleanup.issue {
                        ui.colored_label(ui.visuals().error_fg_color, issue);
                    }
                    if let Some(notice) = &self.cleanup.notice {
                        ui.label(notice);
                    }
                    if let Some(items) = self.cleanup.confirming.clone() {
                        ui.colored_label(
                            ui.visuals().warn_fg_color,
                            format!(
                                "Move {} selected file(s) to the Recycle Bin one at a time? Never deletes permanently. Note: Windows takes a path for the shell call, so a replacement in the instant after FFinder's check cannot be blocked.",
                                items.len()
                            ),
                        );
                        ui.horizontal(|ui| {
                            let cancel_btn = ui.button("Cancel");
                            cancel_btn.request_focus();
                            if cancel_btn.clicked() {
                                self.cleanup.confirming = None;
                            }
                            if ui.button("Move to Recycle Bin").clicked() {
                                confirmed_recycle = Some(items);
                                self.cleanup.confirming = None;
                            }
                        });
                        return;
                    }
                    let busy = self.cleanup.job.is_some() || self.cleanup.recycle_job.is_some();
                    let mut edited = false;
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Folder");
                            edited |= accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cleanup.scope_root)
                                        .hint_text(r"C:\Users\Demo")
                                        .desired_width(220.0),
                                ),
                                "Cleanup folder",
                            )
                            .changed();
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Downloads root");
                            edited |= accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cleanup.downloads_root)
                                        .hint_text("Optional exact Downloads folder")
                                        .desired_width(200.0),
                                ),
                                "Downloads root",
                            )
                            .changed();
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Project roots");
                            edited |= accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.cleanup.project_roots)
                                        .hint_text("Optional; separate with ;")
                                        .desired_width(200.0),
                                ),
                                "Project roots",
                            )
                            .changed();
                        });
                        if ui
                            .add_enabled(
                                !self.cleanup.scope_root.trim().is_empty(),
                                egui::Button::new("Scan"),
                            )
                            .clicked()
                        {
                            start_scan = true;
                        }
                    });
                    if edited {
                        self.cleanup.invalidate();
                    }
                    if busy {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            if ui.button("Cancel").clicked() {
                                if let Some((_, cancel, _)) = &self.cleanup.job {
                                    cancel.store(true, Ordering::Relaxed);
                                }
                                if let Some((_, cancel, _)) = &self.cleanup.recycle_job {
                                    cancel.store(true, Ordering::Relaxed);
                                }
                                self.cleanup.notice = Some("Cancellation requested.".into());
                            }
                        });
                    }
                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        for card in CleanupCard::ALL {
                            if ui
                                .selectable_label(self.cleanup.active_card == card, card.title())
                                .clicked()
                            {
                                self.cleanup.active_card = card;
                            }
                        }
                    });
                    ui.weak(self.cleanup.active_card.warning());
                    if let Some(scan) = &mut self.cleanup.scan {
                        for w in &scan.warnings {
                            ui.colored_label(ui.visuals().warn_fg_color, w);
                        }
                        let est = scan
                            .category_bytes
                            .get(&self.cleanup.active_card)
                            .copied()
                            .unwrap_or(0);
                        let unv = scan
                            .unverified
                            .get(&self.cleanup.active_card)
                            .copied()
                            .unwrap_or(0);
                        ui.label(format!(
                            "Category estimate (deduplicated): {} · Unverified: {unv}",
                            size_text(est)
                        ));
                        let mut selected_for_card = Vec::new();
                        let card_total = scan
                            .items
                            .iter()
                            .filter(|i| i.card == self.cleanup.active_card)
                            .count();
                        if card_total > 200 {
                            ui.weak(format!("Showing first 200 of {card_total} items."));
                        }
                        for item in scan
                            .items
                            .iter_mut()
                            .filter(|i| i.card == self.cleanup.active_card)
                            .take(200)
                        {
                            ui.separator();
                            ui.horizontal_wrapped(|ui| {
                                if item.card.allows_recycle() {
                                    ui.add_enabled(!busy, egui::Checkbox::new(&mut item.selected, ""));
                                    if item.selected {
                                        selected_for_card.push(item.clone());
                                    }
                                }
                                ui.add(
                                    egui::Label::new(crate::archives::escape_member_display(
                                        &item.path,
                                    ))
                                    .wrap(),
                                );
                                ui.weak(&item.detail);
                                if ui.button("Reveal").clicked() {
                                    reveal_path = Some(item.path.clone());
                                }
                            });
                        }
                        if self.cleanup.active_card.allows_recycle()
                            && !selected_for_card.is_empty()
                            && !busy
                            && ui
                                .button(format!(
                                    "Move {} selected to Recycle Bin…",
                                    selected_for_card.len()
                                ))
                                .clicked()
                        {
                            request_confirm = Some(selected_for_card);
                        }
                    }
                });
        });
        if close || modal.should_close() {
            self.cleanup.invalidate();
            self.cleanup.open = false;
            return;
        }
        if let Some(path) = reveal_path {
            let mut shell = PlatformGuiShell { ctx };
            if let Err(err) = shell.open_containing_folder(&path) {
                self.cleanup.issue = Some(err);
            }
        }
        if let Some(items) = request_confirm {
            self.cleanup.confirming = Some(items);
        }
        if let Some(items) = confirmed_recycle
            && let Some(host) = self.file_actions.clone()
        {
            let gen_id = self.cleanup.generation;
            let scope_root = self.cleanup.scope_root.clone();
            let dl_root = (!self.cleanup.downloads_root.trim().is_empty())
                .then(|| self.cleanup.downloads_root.trim().to_owned());
            let covering: Vec<(String, String)> = self
                .state
                .folder_roots
                .iter()
                .filter(|r| {
                    space::is_inside(&scope_root, &r.path) || space::is_inside(&r.path, &scope_root)
                })
                .map(|r| (r.id.clone(), r.path.clone()))
                .collect();
            let factory = (!covering.is_empty()).then(|| self.client_factory.clone());
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let today = chrono::Local::now().date_naive();
            let (tx, rx) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("cleanup-recycle".into())
                .spawn(move || {
                    let (exclusions, warnings) =
                        rename::fetch_root_exclusions(factory, &covering, &flag);
                    if !warnings.is_empty() {
                        let _ = tx.send((
                            0,
                            Some(
                                "Indexed exclusions could not be loaded; nothing was moved.".into(),
                            ),
                        ));
                        return;
                    }
                    let mut moved = 0usize;
                    let mut err = None;
                    for item in &items {
                        if let Err(e) = recycle_single_cleanup_item(
                            &*host,
                            item,
                            &scope_root,
                            dl_root.as_deref(),
                            &exclusions,
                            today,
                            &flag,
                        ) {
                            err = Some(e);
                            break;
                        }
                        moved += 1;
                    }
                    let _ = tx.send((moved, err));
                })
                .is_ok()
            {
                self.cleanup.recycle_job = Some((gen_id, cancel, rx));
            }
        }
        if start_scan && let Some(host) = self.file_actions.clone() {
            let gen_id = self.cleanup.generation;
            let scope_root = self.cleanup.scope_root.clone();
            let dl_root = (!self.cleanup.downloads_root.trim().is_empty())
                .then(|| self.cleanup.downloads_root.trim().to_owned());
            let projects: Vec<String> = self
                .cleanup
                .project_roots
                .split(';')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            let covering: Vec<(String, String)> = self
                .state
                .folder_roots
                .iter()
                .filter(|r| {
                    space::is_inside(&scope_root, &r.path) || space::is_inside(&r.path, &scope_root)
                })
                .map(|r| (r.id.clone(), r.path.clone()))
                .collect();
            let factory = (!covering.is_empty()).then(|| self.client_factory.clone());
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let today = chrono::Local::now().date_naive();
            let (tx, rx) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("cleanup-scan".into())
                .spawn(move || {
                    let (exclusions, mut warnings) =
                        rename::fetch_root_exclusions(factory, &covering, &flag);
                    let mut scan = if !warnings.is_empty() {
                        CleanupScan::default()
                    } else {
                        scan_cleanup(
                            &*host,
                            &scope_root,
                            dl_root.as_deref(),
                            &projects,
                            &exclusions,
                            today,
                            &flag,
                        )
                    };
                    scan.warnings.append(&mut warnings);
                    let _ = tx.send(scan);
                })
                .is_ok()
            {
                self.cleanup.job = Some((gen_id, cancel, rx));
            }
        }
        let _ = icon::RECYCLE;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    struct FakeCleanupHost {
        stamps: Mutex<std::collections::HashMap<String, Result<FileStamp, String>>>,
        dirs: Mutex<std::collections::HashMap<String, Result<Vec<String>, String>>>,
        shortcuts: Mutex<std::collections::HashMap<String, ShortcutStatus>>,
        recycled: Mutex<Vec<String>>,
        fail_recycle: bool,
    }

    impl FakeCleanupHost {
        fn new() -> Self {
            Self {
                stamps: Mutex::new(std::collections::HashMap::new()),
                dirs: Mutex::new(std::collections::HashMap::new()),
                shortcuts: Mutex::new(std::collections::HashMap::new()),
                recycled: Mutex::new(Vec::new()),
                fail_recycle: false,
            }
        }
        fn put_dir(&self, path: &str, id: u8, entries: Vec<&str>) -> FileStamp {
            let s = FileStamp {
                volume: 1,
                id: [id; 16],
                created: 10,
                modified: 10,
                size: 0,
                directory: true,
            };
            self.stamps
                .lock()
                .unwrap()
                .insert(fold_name(&windows_path(path)), Ok(s));
            self.dirs.lock().unwrap().insert(
                fold_name(&windows_path(path)),
                Ok(entries.into_iter().map(str::to_owned).collect()),
            );
            s
        }
        fn put_file(&self, path: &str, id: u8, size: u64, modified: u64) -> FileStamp {
            let s = FileStamp {
                volume: 1,
                id: [id; 16],
                created: 10,
                modified,
                size,
                directory: false,
            };
            self.stamps
                .lock()
                .unwrap()
                .insert(fold_name(&windows_path(path)), Ok(s));
            s
        }
    }

    impl FileActions for FakeCleanupHost {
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
            if self.fail_recycle {
                return Err("Volume has no Recycle Bin.".into());
            }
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
                .get(&fold_name(&windows_path(path)))
                .cloned()
                .unwrap_or_else(|| Err("missing".into()))
        }
        fn list_verified_dir(
            &self,
            path: &str,
            _: Option<FileStamp>,
        ) -> Result<Vec<String>, String> {
            self.dirs
                .lock()
                .unwrap()
                .get(&fold_name(&windows_path(path)))
                .cloned()
                .unwrap_or_else(|| Err("denied".into()))
        }
        fn inspect_shortcut(
            &self,
            path: &str,
            _: Option<FileStamp>,
            _: &AtomicBool,
        ) -> Result<ShortcutStatus, String> {
            self.shortcuts
                .lock()
                .unwrap()
                .get(&fold_name(&windows_path(path)))
                .cloned()
                .ok_or_else(|| "unverifiable".into())
        }
    }

    #[test]
    fn denied_or_excluded_is_not_empty() {
        let host = FakeCleanupHost::new();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let root = r"C:\Work";
        host.put_dir(
            root,
            1,
            vec!["empty", "hidden_dir", "denied", "broken.lnk", "share.lnk"],
        );
        host.put_dir(r"C:\Work\empty", 2, vec![]);
        host.put_dir(r"C:\Work\hidden_dir", 3, vec![".hidden"]);
        host.put_file(r"C:\Work\hidden_dir\.hidden", 4, 10, FILETIME_UNIX_EPOCH);
        // Denied dir fails list_verified_dir.
        host.stamps.lock().unwrap().insert(
            fold_name(r"C:\Work\denied"),
            Ok(FileStamp {
                volume: 1,
                id: [5; 16],
                created: 10,
                modified: 10,
                size: 0,
                directory: true,
            }),
        );
        host.put_file(r"C:\Work\broken.lnk", 6, 512, FILETIME_UNIX_EPOCH);
        host.shortcuts.lock().unwrap().insert(
            fold_name(r"C:\Work\broken.lnk"),
            ShortcutStatus::BrokenLocal {
                target: r"C:\gone.exe".into(),
            },
        );
        host.put_file(r"C:\Work\share.lnk", 7, 512, FILETIME_UNIX_EPOCH);
        host.shortcuts.lock().unwrap().insert(
            fold_name(r"C:\Work\share.lnk"),
            ShortcutStatus::Unverifiable {
                reason: "network share".into(),
            },
        );
        let excl = ffinder_folder_index::parse_exclusions(&["empty".into()]).unwrap();
        assert!(is_verified_empty_dir(&host, Path::new(root), r"C:\Work\empty", &excl).is_err());
        let scan = scan_cleanup(&host, root, None, &[], &[], today, &AtomicBool::new(false));
        let empties: Vec<_> = scan
            .items
            .iter()
            .filter(|i| i.card == CleanupCard::EmptyFolders)
            .map(|i| i.path.as_str())
            .collect();
        assert_eq!(empties, vec![r"C:\Work\empty"]);
        assert!(
            !scan
                .items
                .iter()
                .any(|i| i.path.contains("hidden_dir") || i.path.contains("denied"))
        );
        assert_eq!(
            scan.unverified
                .get(&CleanupCard::EmptyFolders)
                .copied()
                .unwrap_or(0),
            1
        );
        let broken: Vec<_> = scan
            .items
            .iter()
            .filter(|i| i.card == CleanupCard::BrokenShortcuts)
            .map(|i| i.path.as_str())
            .collect();
        assert_eq!(broken, vec![r"C:\Work\broken.lnk"]);
        assert_eq!(
            scan.unverified
                .get(&CleanupCard::BrokenShortcuts)
                .copied()
                .unwrap_or(0),
            1
        );
    }

    #[test]
    fn changed_candidate_stays_put() {
        let host = FakeCleanupHost::new();
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let old_ft = FILETIME_UNIX_EPOCH + 1000 * 10_000_000;
        let fresh_ft = FILETIME_UNIX_EPOCH + 1_798_500_000 * 10_000_000;
        let s = host.put_file(r"C:\Work\setup.msi", 1, 5000, old_ft);
        let item = CleanupItem {
            card: CleanupCard::OldInstallers,
            path: r"C:\Work\setup.msi".into(),
            stamp: s,
            detail: String::new(),
            selected: true,
        };
        // Empty folders & build dirs can never recycle.
        let dir_item = CleanupItem {
            card: CleanupCard::EmptyFolders,
            path: r"C:\Work\empty".into(),
            stamp: s,
            detail: String::new(),
            selected: true,
        };
        assert!(
            recycle_single_cleanup_item(
                &host,
                &dir_item,
                r"C:\Work",
                None,
                &[],
                today,
                &AtomicBool::new(false)
            )
            .is_err()
        );
        // Modified installer after review is rejected.
        host.put_file(r"C:\Work\setup.msi", 1, 5000, fresh_ft);
        assert!(
            recycle_single_cleanup_item(
                &host,
                &item,
                r"C:\Work",
                None,
                &[],
                today,
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert!(host.recycled.lock().unwrap().is_empty());
        // Restored old installer succeeds one file at a time; protected path fails.
        host.put_file(r"C:\Work\setup.msi", 1, 5000, old_ft);
        recycle_single_cleanup_item(
            &host,
            &item,
            r"C:\Work",
            None,
            &[],
            today,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(host.recycled.lock().unwrap().len(), 1);

        let sys_item = CleanupItem {
            card: CleanupCard::OldInstallers,
            path: r"C:\Windows\System32\setup.msi".into(),
            stamp: s,
            detail: String::new(),
            selected: true,
        };
        assert!(
            recycle_single_cleanup_item(
                &host,
                &sys_item,
                r"C:\Windows",
                None,
                &[],
                today,
                &AtomicBool::new(false)
            )
            .is_err()
        );
    }

    #[test]
    fn cleanup_dialog_fits_a_narrow_window() {
        for scale in [1.0, 1.5, 2.0] {
            let mut app = FFinderGuiApp::with_state(
                StartupErrorClient {
                    error: GuiServiceError::transport("offline"),
                },
                FFinderGuiState::new(),
            );
            app.last_refresh_attempt = Some(std::time::Instant::now());
            app.file_actions = Some(Arc::new(FakeCleanupHost::new()));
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
            app.open_cleanup(Some(r"C:\Work".into()));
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
            for label in ["Cleanup suggestions", "Close", "Cleanup folder", "Scan"] {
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
