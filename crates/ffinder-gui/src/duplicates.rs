//! Finds files with the same contents, only when the user asks.
//! See `docs/adr/0013-reading-file-contents-on-request.md`.
use super::preview::is_online_only;
use super::search_view::{RowMenu, RowRequest, count_text, row_menu};
use super::space::is_inside;
use super::theme::{self, icon};
use super::*;
use egui::{Align, Layout, RichText};
use ffinder_core_model::ItemKind;
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::hash::{DefaultHasher, Hasher};
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64};
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// Smaller files are many and free little.
fn minimum_bytes(text: &str) -> Option<u64> {
    let bytes = text.trim().parse::<f64>().ok()? * 1_000_000.0;
    (1.0..u64::MAX as f64)
        .contains(&bytes)
        .then_some(bytes.round() as u64)
}
const MAX_FILES: usize = 100_000;
const END_BYTES: u64 = 64 * 1024;
const CHUNK_BYTES: usize = 1024 * 1024;
const ROW_HEIGHT: f32 = 32.0;

#[derive(Clone)]
struct Candidate {
    path: String,
    bytes: u64,
    created: u32,
}

type FileId = (u64, [u8; 16]);

#[derive(Clone, Debug, PartialEq)]
struct Copy {
    id: Option<FileId>,
    path: String,
    marked: bool,
}

struct Group {
    bytes: u64,
    /// At least two, the oldest first.
    copies: Vec<Copy>,
}

impl Group {
    fn extra_bytes(&self) -> u64 {
        self.bytes.saturating_mul(self.copies.len() as u64 - 1)
    }
}

#[derive(Default)]
struct Found {
    groups: Vec<Group>,
    /// Files that could not be read or are only online.
    skipped: usize,
}

#[derive(Default)]
struct Progress {
    done: AtomicU64,
    total: AtomicU64,
    stop: AtomicBool,
}

enum Stage {
    Listing {
        files: Vec<Candidate>,
        offset: usize,
    },
    Comparing(Receiver<Found>),
    Done(Found),
    Failed(String),
}

pub(super) struct Duplicates {
    /// `None` means all locations.
    folder: Option<String>,
    minimum: u64,
    minimum_edit: String,
    stage: Stage,
    /// The list ended early.
    limited: bool,
    progress: Arc<Progress>,
    issue: Option<String>,
}

impl Drop for Duplicates {
    fn drop(&mut self) {
        self.progress.stop.store(true, Ordering::Relaxed);
    }
}

/// Folders of Windows and of programs. Their copies are there on purpose.
/// Only the part of the path below `folder` counts.
fn belongs_to_programs(path: &str, folder: Option<&str>) -> bool {
    let known = folder.map_or(0, |folder| {
        let parts = folder.split(['/', '\\']);
        parts.filter(|part| !part.is_empty()).count()
    });
    let path = path.to_lowercase();
    let parts: Vec<&str> = path.split(['/', '\\']).collect();
    let folders = &parts[..parts.len().saturating_sub(1)];
    folders.iter().enumerate().skip(known).any(|(at, name)| {
        name.starts_with(['.', '$'])
            || matches!(*name, "appdata" | "node_modules" | "__pycache__")
            || at == 1
                && matches!(
                    *name,
                    "windows"
                        | "program files"
                        | "program files (x86)"
                        | "programdata"
                        | "windowsapps"
                        | "system volume information"
                )
    })
}

type Identity<'a> = &'a dyn Fn(&File) -> Option<(u64, [u8; 16])>;

/// A quick value that differs for most files with different contents.
/// `None` for another name of a file that was seen before.
fn ends(
    file: &Candidate,
    identity: Identity,
    seen: &mut HashSet<FileId>,
) -> io::Result<Option<(u64, Option<FileId>)>> {
    let mut open = open(file)?;
    let id = identity(&open);
    if id.is_some_and(|identity| !seen.insert(identity)) {
        return Ok(None);
    }
    let mut hasher = DefaultHasher::new();
    let mut bytes = Vec::new();
    (&open).take(END_BYTES).read_to_end(&mut bytes)?;
    hasher.write(&bytes);
    bytes.clear();
    open.seek(SeekFrom::Start(file.bytes.saturating_sub(END_BYTES)))?;
    open.take(END_BYTES).read_to_end(&mut bytes)?;
    hasher.write(&bytes);
    Ok(Some((hasher.finish(), id)))
}

/// Opens a file that still has the listed size.
fn open(file: &Candidate) -> io::Result<File> {
    let path = windows_path(&file.path);
    let metadata = std::fs::symlink_metadata(&path)?;
    if !metadata.is_file() || metadata.len() != file.bytes || is_online_only(&metadata) {
        return Err(io::Error::other("changed or only online"));
    }
    File::open(path)
}

/// Compares every byte.
fn same_contents(a: &Candidate, b: &Candidate, progress: &Progress) -> io::Result<bool> {
    compare(open(a)?, open(b)?, progress)
}

fn compare(mut a: File, mut b: File, progress: &Progress) -> io::Result<bool> {
    let (mut left, mut right) = (vec![0; CHUNK_BYTES], vec![0; CHUNK_BYTES]);
    let fill = |file: &mut File, buffer: &mut [u8]| -> io::Result<usize> {
        let mut filled = 0;
        while filled < buffer.len() {
            match file.read(&mut buffer[filled..]) {
                Ok(0) => break,
                Ok(count) => filled += count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(filled)
    };
    loop {
        if progress.stop.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let count = fill(&mut a, &mut left)?;
        if count != fill(&mut b, &mut right)? || left[..count] != right[..count] {
            return Ok(false);
        }
        if count == 0 {
            return Ok(true);
        }
        progress.done.fetch_add(count as u64, Ordering::Relaxed);
    }
}

fn find(mut files: Vec<Candidate>, identity: Identity, progress: &Progress) -> Found {
    // The oldest copy is probably the original.
    files.sort_by(|a, b| {
        let order = |file: &Candidate| (!file.bytes, file.created);
        order(a).cmp(&order(b)).then_with(|| a.path.cmp(&b.path))
    });
    files.dedup_by(|a, b| a.path == b.path);
    let same_size = || {
        files
            .chunk_by(|a, b| a.bytes == b.bytes)
            .filter(|files| files.len() > 1)
    };
    let bytes = |files: &[Candidate]| files[0].bytes.saturating_mul(files.len() as u64);
    let total = same_size().map(bytes).fold(0, u64::saturating_add);
    progress.total.store(total, Ordering::Relaxed);
    let mut found = Found::default();
    let mut finished = 0u64;
    for files in same_size() {
        let mut seen = HashSet::new();
        let mut ids = HashMap::new();
        let mut likely: HashMap<u64, Vec<&Candidate>> = HashMap::new();
        for file in files {
            if progress.stop.load(Ordering::Relaxed) {
                return found;
            }
            match ends(file, identity, &mut seen) {
                Ok(Some((ends, id))) => {
                    ids.insert(&file.path, id);
                    likely.entry(ends).or_default().push(file);
                }
                Ok(None) => {}
                Err(_) => found.skipped += 1,
            }
        }
        for files in likely.into_values().filter(|files| files.len() > 1) {
            let mut kinds: Vec<Vec<&Candidate>> = Vec::new();
            'files: for file in files {
                for kind in &mut kinds {
                    match same_contents(kind[0], file, progress) {
                        Ok(true) => {
                            kind.push(file);
                            continue 'files;
                        }
                        Ok(false) => {}
                        Err(_) => {
                            found.skipped += 1;
                            continue 'files;
                        }
                    }
                }
                kinds.push(vec![file]);
            }
            for copies in kinds.into_iter().filter(|copies| copies.len() > 1) {
                found.groups.push(Group {
                    bytes: copies[0].bytes,
                    copies: copies
                        .into_iter()
                        .map(|file| Copy {
                            id: ids[&file.path],
                            path: file.path.clone(),
                            marked: false,
                        })
                        .collect(),
                });
            }
        }
        finished = finished.saturating_add(bytes(files));
        progress.done.store(finished, Ordering::Relaxed);
    }
    found
        .groups
        .sort_by_key(|group| std::cmp::Reverse(group.extra_bytes()));
    found
}

/// Frozen when the question opens. Revalidate on the worker after confirmation.
pub(super) struct Selection {
    pairs: Vec<(Copy, Copy, u64)>,
}

impl Selection {
    pub fn paths(&self) -> Vec<String> {
        self.pairs
            .iter()
            .map(|(_, selected, _)| windows_path(&selected.path))
            .collect()
    }

    pub fn verify(&self, identity: Identity) -> Result<(), String> {
        let progress = Progress::default();
        for (keep, selected, bytes) in &self.pairs {
            let changed = || {
                format!(
                    "Could not verify both copies of {}. Nothing was moved. Search again.",
                    display_name_from_path(&selected.path)
                )
            };
            let checked = |copy: &Copy| {
                let file = open(&Candidate {
                    path: copy.path.clone(),
                    bytes: *bytes,
                    created: 0,
                })
                .ok()?;
                (identity(&file)? == copy.id?).then_some(file)
            };
            let a = checked(keep).ok_or_else(changed)?;
            let b = checked(selected).ok_or_else(changed)?;
            if keep.id == selected.id || !compare(a, b, &progress).unwrap_or(false) {
                return Err(changed());
            }
        }
        Ok(())
    }
}

impl Found {
    fn marked(&self) -> impl Iterator<Item = (&Group, &Copy)> {
        self.groups.iter().flat_map(|group| {
            let marked = group.copies.iter().filter(|copy| copy.marked);
            marked.map(move |copy| (group, copy))
        })
    }

    /// Selects all copies but the oldest of each file, or nothing.
    fn mark_extra(&mut self, marked: bool) {
        for group in &mut self.groups {
            for (index, copy) in group.copies.iter_mut().enumerate() {
                copy.marked = marked && index > 0;
            }
        }
    }

    fn selection(&self) -> Result<Selection, String> {
        let mut pairs = Vec::new();
        for group in &self.groups {
            let keep = group
                .copies
                .iter()
                .find(|copy| !copy.marked)
                .ok_or("Keep at least one copy of each file.")?;
            for selected in group.copies.iter().filter(|copy| copy.marked) {
                pairs.push((keep.clone(), selected.clone(), group.bytes));
            }
        }
        Ok(Selection { pairs })
    }

    /// Only remove paths in the confirmed, successful shell operation.
    fn recycled(&mut self, paths: &[String]) {
        let moved: HashSet<_> = paths.iter().collect();
        for group in &mut self.groups {
            group
                .copies
                .retain(|copy| !moved.contains(&windows_path(&copy.path)));
        }
        self.groups.retain(|group| group.copies.len() > 1);
    }
}

impl FFinderGuiApp {
    /// Starts with the folder that the disk space page shows.
    pub(super) fn find_duplicates(&mut self, folder: Option<String>) {
        self.compare_duplicates(folder, "1".into());
    }

    fn compare_duplicates(&mut self, folder: Option<String>, minimum_edit: String) {
        let Some(minimum) = minimum_bytes(&minimum_edit) else {
            return;
        };
        self.duplicates = Some(Duplicates {
            folder,
            minimum,
            minimum_edit,
            stage: Stage::Listing {
                files: Vec::new(),
                offset: 0,
            },
            limited: false,
            progress: Arc::default(),
            issue: None,
        });
    }

    /// The next request for the largest files, if the list is not complete.
    pub(super) fn duplicate_request(&self) -> Option<SearchRequest> {
        let Some(Stage::Listing { offset, .. }) = self.duplicates.as_ref().map(|it| &it.stage)
        else {
            return None;
        };
        Some(SearchRequest {
            query: String::new(),
            page: PageSpec {
                offset: *offset,
                limit: MAX_SEARCH_ROWS,
            },
            cancellation_id: None,
            sort: Some(SortOrder {
                field: GuiSortColumn::Size,
                descending: true,
            }),
            preferred: Vec::new(),
        })
    }

    pub(super) fn receive_duplicate_files(
        &mut self,
        ctx: &egui::Context,
        page: &PageSpec,
        response: ServiceReply,
    ) {
        let Some(duplicates) = &mut self.duplicates else {
            return;
        };
        let Stage::Listing { files, offset } = &mut duplicates.stage else {
            return;
        };
        // A reply to a search that was closed meanwhile.
        if page.offset != *offset {
            return;
        }
        let (rows, total) = match response {
            Ok(IpcResponse::FilePage { preview: true, .. }) => {
                duplicates.stage = Stage::Failed(
                    "FFinder is still reading your drives. Try again when it is done.".into(),
                );
                return;
            }
            Ok(IpcResponse::FilePage { rows, total, .. }) => (rows, total),
            Ok(IpcResponse::Error { message, .. }) => {
                duplicates.stage = Stage::Failed(message);
                return;
            }
            _ => {
                duplicates.stage = Stage::Failed("The service did not answer. Try again.".into());
                return;
            }
        };
        let folder = duplicates.folder.as_deref();
        let mut complete = rows.is_empty() || *offset + rows.len() >= total;
        *offset += rows.len();
        for row in &rows {
            let Some(metadata) = row.metadata() else {
                continue;
            };
            if metadata.size_bytes < duplicates.minimum {
                complete = true;
                break;
            }
            if metadata.kind == ItemKind::File
                && folder.is_none_or(|folder| is_inside(row.path(), folder))
                && !belongs_to_programs(row.path(), folder)
            {
                if files.len() == MAX_FILES {
                    duplicates.limited = true;
                    complete = true;
                    break;
                }
                files.push(Candidate {
                    path: row.path().to_owned(),
                    bytes: metadata.size_bytes,
                    created: metadata.times.created,
                });
            }
        }
        if files.len() >= MAX_FILES {
            duplicates.limited |= !complete;
            complete = true;
        }
        if complete {
            let files = std::mem::take(files);
            let progress = Arc::clone(&duplicates.progress);
            let actions = self.file_actions.clone();
            let ctx = ctx.clone();
            let (sender, receiver) = channel();
            std::thread::spawn(move || {
                let identity = |file: &File| actions.as_ref()?.identity(file);
                let _ = sender.send(find(files, &identity, &progress));
                ctx.request_repaint();
            });
            duplicates.stage = Stage::Comparing(receiver);
        }
    }

    pub(super) fn refresh_duplicates(&mut self, paths: &[String]) {
        if let Some(Duplicates {
            stage: Stage::Done(found),
            ..
        }) = &mut self.duplicates
        {
            found.recycled(paths);
        }
    }

    pub(super) fn render_duplicates(&mut self, ctx: &egui::Context) {
        if let Some(duplicates) = &mut self.duplicates
            && let Stage::Comparing(result) = &duplicates.stage
        {
            match result.try_recv() {
                Ok(found) => duplicates.stage = Stage::Done(found),
                Err(TryRecvError::Disconnected) => {
                    duplicates.stage = Stage::Failed("The search stopped unexpectedly.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                }
            }
        }
        let fill = egui::Frame::new().fill(ctx.style().visuals.panel_fill);
        let mut close = false;
        egui::TopBottomPanel::top("duplicates_header")
            .frame(fill.inner_margin(egui::Margin::symmetric(16, 10)))
            .show(ctx, |ui| close = self.render_duplicates_header(ui));
        let listed = self.duplicates.as_ref().is_some_and(
            |duplicates| matches!(&duplicates.stage, Stage::Done(found) if !found.groups.is_empty()),
        );
        egui::TopBottomPanel::bottom("duplicates_actions")
            .frame(fill.inner_margin(egui::Margin::symmetric(16, 8)))
            .show_animated(ctx, listed, |ui| self.render_duplicate_actions(ui));
        egui::CentralPanel::default()
            .frame(fill.inner_margin(egui::Margin::symmetric(16, 8)))
            .show(ctx, |ui| {
                self.render_notices(ui);
                self.render_duplicate_list(ui);
            });
        if close {
            self.duplicates = None;
        }
    }

    fn render_duplicates_header(&mut self, ui: &mut egui::Ui) -> bool {
        let mut close = false;
        ui.horizontal(|ui| {
            let back = theme::show_icon_button(ui, icon::BACK, "Back to disk space");
            let escape = self.recycle.is_none()
                && ui.input(|input| input.key_pressed(egui::Key::Escape))
                && !egui::Popup::is_any_open(ui.ctx());
            close = self.recycle.is_none() && (back.clicked() || escape);
            ui.label(theme::strong("Duplicate files").size(16.0));
        });
        if let Some(scan) = &mut self.duplicates {
            let place = scan
                .folder
                .as_deref()
                .map_or_else(|| "all locations".to_owned(), windows_path);
            theme::muted(
                ui,
                format!(
                    "Comparing files of at least {} in {place}. Windows and program folders are skipped.",
                    size_text(scan.minimum)
                ),
            );
            let mut restart = None;
            ui.horizontal_wrapped(|ui| {
                ui.label("Minimum size (MB)");
                accessible(
                    ui.add(egui::TextEdit::singleline(&mut scan.minimum_edit).desired_width(80.0)),
                    "Minimum size in megabytes",
                );
                let valid = minimum_bytes(&scan.minimum_edit).is_some();
                if ui
                    .add_enabled(
                        valid && self.recycle.is_none(),
                        egui::Button::new("Compare again"),
                    )
                    .clicked()
                {
                    restart = Some((scan.folder.clone(), scan.minimum_edit.clone()));
                }
                if !valid {
                    ui.colored_label(ui.visuals().error_fg_color, "Enter a positive size.");
                }
            });
            if let Some((folder, minimum)) = restart {
                self.compare_duplicates(folder, minimum);
            }
        }
        close
    }

    fn render_duplicate_actions(&mut self, ui: &mut egui::Ui) {
        let Some(Duplicates {
            stage: Stage::Done(found),
            issue,
            ..
        }) = &mut self.duplicates
        else {
            return;
        };
        if let Some(issue) = &issue {
            ui.colored_label(ui.visuals().error_fg_color, issue);
        }
        if found.groups.is_empty() || self.file_actions.is_none() {
            return;
        }
        let (count, bytes) = found
            .marked()
            .fold((0, 0u64), |(count, bytes), (group, _)| {
                (count + 1, bytes.saturating_add(group.bytes))
            });
        // Asked after the closure, which holds the list.
        let mut chosen = None;
        ui.horizontal_wrapped(|ui| {
            if count == 0 {
                if ui.button("Select all but the oldest copy").clicked() {
                    found.mark_extra(true);
                }
                return;
            }
            let text = format!(
                "Move {} to Recycle Bin…  ({})",
                count_text(count),
                size_text(bytes)
            );
            if ui.add(theme::primary_button(ui, &text)).clicked() && self.recycle.is_none() {
                match found.selection() {
                    Ok(selection) => {
                        *issue = None;
                        chosen = Some(selection);
                    }
                    Err(error) => *issue = Some(error),
                }
            }
            if ui.button("Clear selection").clicked() {
                found.mark_extra(false);
            }
        });
        if let Some(selection) = chosen {
            self.question(selection.paths(), Some(selection));
        }
    }

    fn render_duplicate_list(&mut self, ui: &mut egui::Ui) {
        if let Some(issue) = &self.state.last_action_issue {
            ui.colored_label(ui.visuals().error_fg_color, issue);
        }
        let Some(duplicates) = &mut self.duplicates else {
            return;
        };
        let found = match &mut duplicates.stage {
            Stage::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message.as_str());
                return;
            }
            Stage::Listing { files, .. } => {
                let count = count_text(files.len());
                theme::muted(ui, format!("Listing large files… {count}"));
                return;
            }
            Stage::Comparing(_) => {
                let done = duplicates.progress.done.load(Ordering::Relaxed);
                let total = duplicates.progress.total.load(Ordering::Relaxed);
                theme::muted(ui, "Comparing files of the same size…");
                let share = done.min(total) as f32 / total.max(1) as f32;
                let text = format!("{} of {}", size_text(done.min(total)), size_text(total));
                ui.add(
                    egui::ProgressBar::new(share)
                        .desired_width(ui.available_width().min(480.0))
                        .text(text),
                );
                return;
            }
            Stage::Done(found) => found,
        };
        let extra = found.groups.iter().map(Group::extra_bytes);
        let extra = extra.fold(0, u64::saturating_add);
        let mut summary = if found.groups.is_empty() {
            "No duplicates found.".to_owned()
        } else {
            let count = count_text(found.groups.len());
            format!(
                "Files with copies: {count}. Estimated recoverable space is {}.",
                size_text(extra)
            )
        };
        if found.skipped > 0 {
            let count = count_text(found.skipped);
            summary += &format!(" Files that could not be read or are only online: {count}.");
        }
        if duplicates.limited {
            let count = count_text(MAX_FILES);
            summary += &format!(" Only the {count} largest files were compared.");
        }
        ui.add(egui::Label::new(summary).wrap());
        ui.add_space(4.0);
        // A headline for each file, then its copies.
        let rows: Vec<(usize, Option<usize>)> = found
            .groups
            .iter()
            .enumerate()
            .flat_map(|(group, it)| {
                let copies = (0..it.copies.len()).map(move |copy| (group, Some(copy)));
                std::iter::once((group, None)).chain(copies)
            })
            .collect();
        let mut request = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, range| {
                for (group, copy) in &rows[range] {
                    let group = &mut found.groups[*group];
                    let Some(copy) = *copy else {
                        render_group(ui, group);
                        continue;
                    };
                    // One copy always stays.
                    let unmarked = group.copies.iter().filter(|copy| !copy.marked).count();
                    let copy = &mut group.copies[copy];
                    let last = !copy.marked && unmarked == 1;
                    if let Some(chosen) = render_copy(ui, copy, last) {
                        request = Some((copy.path.clone(), chosen));
                    }
                }
            });
        if let Some((path, chosen)) = request {
            self.run_row_request(ui.ctx(), &path, chosen);
        }
    }
}

fn row_ui(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    let size = egui::vec2(ui.available_width(), ROW_HEIGHT);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
        ui.set_min_size(size);
        content(ui);
    });
}

fn render_group(ui: &mut egui::Ui, group: &Group) {
    row_ui(ui, |ui| {
        let name = display_name_from_path(&group.copies[0].path);
        let (glyph, color) = theme::file_icon(ui, &name, false);
        theme::paint_icon(ui, glyph, 16.0, color);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let count = count_text(group.copies.len());
            let text = format!("{count} copies of {}", size_text(group.bytes));
            ui.label(RichText::new(text).weak());
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(egui::Label::new(theme::strong(name)).truncate());
            });
        });
    });
}

fn render_copy(ui: &mut egui::Ui, copy: &mut Copy, last: bool) -> Option<RowRequest> {
    let mut request = None;
    row_ui(ui, |ui| {
        ui.add_space(24.0);
        let path = windows_path(&copy.path);
        let mark = ui.add_enabled(!last, egui::Checkbox::without_text(&mut copy.marked));
        let mark = mark.on_disabled_hover_text("One copy always stays.");
        accessible(mark, &format!("Select {path}"));
        let label = egui::Label::new(path).truncate().selectable(false);
        let row = ui.add(label.sense(egui::Sense::click()));
        if row.clicked() && !last {
            copy.marked = !copy.marked;
        }
        row.context_menu(|ui| row_menu(ui, &RowMenu::default(), &mut request));
    });
    request
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(directory: &std::path::Path, files: &[(&str, &[u8])]) -> Vec<Candidate> {
        let list = files.iter().zip(1..);
        list.map(|((name, bytes), created)| {
            let path = directory.join(name);
            std::fs::write(&path, bytes).unwrap();
            Candidate {
                path: path.to_str().unwrap().to_owned(),
                bytes: bytes.len() as u64,
                created,
            }
        })
        .collect()
    }

    fn names(found: &Found) -> Vec<Vec<String>> {
        let names = |group: &Group| {
            let copies = group.copies.iter();
            copies
                .map(|copy| display_name_from_path(&copy.path))
                .collect()
        };
        found.groups.iter().map(names).collect()
    }

    #[test]
    fn only_equal_contents_count_as_duplicates() {
        let directory = tempfile::tempdir().unwrap();
        let mut large = vec![7u8; 3 * CHUNK_BYTES];
        let copy = large.clone();
        // Differs only in the middle, where the quick check does not look.
        large[CHUNK_BYTES + 5] = 8;
        let mut list = files(
            directory.path(),
            &[
                ("original", &copy),
                ("middle", &large),
                ("copy", &copy),
                ("small 1", b"abc"),
                ("small 2", b"abd"),
                ("small 3", b"abc"),
                ("alone", b"abcd"),
            ],
        );
        list.push(Candidate {
            path: directory.path().join("gone").to_str().unwrap().into(),
            bytes: 3,
            created: 1,
        });
        // The same file listed twice is not a copy.
        list.push(list[0].clone());
        let progress = Progress::default();
        let mut found = find(list, &|_| None, &progress);
        assert_eq!(
            names(&found),
            [["original", "copy"], ["small 1", "small 3"]]
        );
        assert_eq!(found.skipped, 1);
        let [done, total] = [&progress.done, &progress.total].map(|it| it.load(Ordering::Relaxed));
        assert_eq!(done, total);

        found.mark_extra(true);
        assert_eq!(found.selection().unwrap().paths().len(), 2);
        std::fs::remove_file(directory.path().join("small 3")).unwrap();
        found.recycled(&[directory
            .path()
            .join("small 3")
            .to_string_lossy()
            .into_owned()]);
        assert_eq!(names(&found), [["original", "copy"]]);
        // Nothing may go if the copy that stays is gone.
        std::fs::write(directory.path().join("original"), "new").unwrap();
        assert!(found.selection().unwrap().verify(&|_| None).is_err());
    }

    #[test]
    fn duplicate_selection_rechecks_both_files_after_confirmation() {
        let directory = tempfile::tempdir().unwrap();
        let list = files(directory.path(), &[("keep", b"one"), ("remove", b"one")]);
        let serial = AtomicU64::default();
        let mut found = find(
            list,
            &|_| Some((serial.fetch_add(1, Ordering::Relaxed), [0; 16])),
            &Progress::default(),
        );
        found.mark_extra(true);
        let selection = found.selection().unwrap();
        let check = || {
            serial.store(0, Ordering::Relaxed);
            selection.verify(&|_| Some((serial.fetch_add(1, Ordering::Relaxed), [0; 16])))
        };
        assert!(check().is_ok());
        assert!(selection.verify(&|_| Some((9, [0; 16]))).is_err());
        assert!(selection.verify(&|_| None).is_err());
        std::fs::write(directory.path().join("keep"), b"two").unwrap();
        assert!(check().is_err());
        std::fs::write(directory.path().join("keep"), b"one").unwrap();
        std::fs::write(directory.path().join("remove"), b"two").unwrap();
        assert!(check().is_err());
        std::fs::remove_file(directory.path().join("keep")).unwrap();
        assert!(check().is_err());
    }

    #[test]
    fn duplicate_minimum_accepts_fractional_megabytes_and_rejects_bad_input() {
        assert_eq!(minimum_bytes("0.25"), Some(250_000));
        assert_eq!(minimum_bytes("10"), Some(10_000_000));
        for invalid in ["0", "-2", "NaN", "inf", "", "1e90"] {
            assert!(minimum_bytes(invalid).is_none());
        }
    }

    #[test]
    fn other_names_of_one_file_are_not_copies() {
        let directory = tempfile::tempdir().unwrap();
        let list = files(directory.path(), &[("a", b"abc"), ("b", b"abc")]);
        let same = find(list.clone(), &|_| Some((1, [0; 16])), &Progress::default());
        assert!(same.groups.is_empty());
        assert_eq!(same.skipped, 0);
        let stopped = Progress::default();
        stopped.stop.store(true, Ordering::Relaxed);
        assert!(find(list, &|_| None, &stopped).groups.is_empty());
    }

    #[test]
    fn folders_of_programs_are_left_out_unless_chosen() {
        for path in [
            "C:/Windows/a.dll",
            "C:/Program Files/App/a.dll",
            "C:/Users/Sam/AppData/Local/a.bin",
            "D:/code/node_modules/a.js",
            "D:/code/.git/a.pack",
            "C:/$Recycle.Bin/a",
        ] {
            assert!(belongs_to_programs(path, None), "{path}");
            assert!(belongs_to_programs(path, Some("C:/")), "{path}");
        }
        for path in ["D:/Windows photos/a.jpg", "D:/old/Windows/a.jpg", "C:/.a"] {
            assert!(!belongs_to_programs(path, None), "{path}");
        }
        let chosen = Some("C:/Users/Sam/AppData");
        assert!(!belongs_to_programs("C:/Users/Sam/AppData/a.bin", chosen));
    }
}
