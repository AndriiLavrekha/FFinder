//! Selecting several results and acting on their files.
use super::search_view::RowRequest;
use super::*;
use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::JoinHandle;

/// Opening many files at once can bury the desktop in windows.
const MAX_OPEN: usize = 20;
/// Names shown before the rest is only counted.
const NAMED_FILES: usize = 6;

/// File actions that need the Windows shell. Paths use backslashes.
pub trait FileActions: Send + Sync {
    fn find_locks(
        &self,
        _path: &str,
        _expected: Option<FileStamp>,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<LockReport, String> {
        Err("Windows lock lookup is unavailable.".into())
    }

    fn switch_to_holder(&self, _holder: &LockHolder) -> Result<(), String> {
        Err("Window activation is unavailable.".into())
    }
    fn preview_changes(
        &self,
        _kind: ChangeKind,
        _inputs: &[ChangeInput],
        _exclusions: &[RootExclusions],
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ChangePlan, String> {
        Err("File changes are unavailable.".into())
    }

    fn apply_changes(
        &self,
        _plan: &ChangePlan,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ChangeReport, String> {
        Err("File changes are unavailable.".into())
    }

    fn change_status(&self) -> Result<ChangeStatus, String> {
        Err("File changes are unavailable.".into())
    }

    fn acknowledge_changes(&self, _expected_id: u128) -> Result<String, String> {
        Err("Recovery is unavailable.".into())
    }

    fn inspect(&self, _path: &str) -> Result<FileStamp, String> {
        Err("Local file inspection is unavailable.".into())
    }

    fn collections(
        &self,
        _edit: Option<ffinder_user_profile::collections::Edit>,
    ) -> Result<ffinder_user_profile::collections::Catalog, String> {
        Err("Saved collections are unavailable.".into())
    }
    fn tags(
        &self,
        _edit: Option<ffinder_user_profile::tags::TagEdit>,
    ) -> Result<ffinder_user_profile::tags::TagCatalog, String> {
        Err("Tag storage is unavailable.".into())
    }
    /// Runs bounded, isolated text extraction on one verified local document.
    fn extract_document(
        &self,
        _path: &str,
        _expected: Option<FileStamp>,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<DocumentExtraction, String> {
        Err("Isolated document extraction is unavailable.".into())
    }
    /// Opens a verified local regular file for reading (no reparse points, no
    /// offline/placeholder recall, pinned parent chain) and returns its handle
    /// and observed stamp.
    fn open_verified_read(
        &self,
        _path: &str,
        _expected: Option<FileStamp>,
    ) -> Result<(std::fs::File, FileStamp), String> {
        Err("Verified file reading is unavailable.".into())
    }
    /// Reads the current stamp directly from an already-open verified handle.
    fn stamp_open(&self, _file: &std::fs::File) -> Result<FileStamp, String> {
        Err("Verified file inspection is unavailable.".into())
    }
    /// Writes a new UTF-8 report through A4 exclusive staging without replacing
    /// an existing file.
    fn write_new_report(&self, _destination: &str, _bytes: &[u8]) -> Result<(), String> {
        Err("Report export is unavailable.".into())
    }
    /// Lists direct children of a verified non-reparse directory (holding its
    /// pinned check before reading entry names).
    fn list_verified_dir(
        &self,
        path: &str,
        expected: Option<FileStamp>,
    ) -> Result<Vec<String>, String> {
        let cur = self.inspect(path)?;
        if !cur.directory {
            return Err("Path is not a folder.".into());
        }
        if let Some(exp) = expected
            && (exp.volume != cur.volume || exp.id != cur.id || exp.created != cur.created)
        {
            return Err("Folder changed before listing.".into());
        }
        let mut names = Vec::new();
        for entry in
            std::fs::read_dir(path).map_err(|_| "Folder could not be listed.".to_owned())?
        {
            let entry = entry.map_err(|_| "Folder entry could not be read.".to_owned())?;
            names.push(entry.file_name().to_string_lossy().into_owned());
        }
        Ok(names)
    }
    /// Passively inspects a local `.lnk` shortcut inside the restricted worker
    /// without COM resolution, network access, or icon loading.
    fn inspect_shortcut(
        &self,
        _path: &str,
        _expected: Option<FileStamp>,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ShortcutStatus, String> {
        Err("Shortcut inspection is unavailable.".into())
    }
    /// Computes an orientation-corrected perceptual dHash and bounded
    /// `<= 256x256` RGBA thumbnail inside the B3 Low-IL restricted worker.
    fn fingerprint_image(
        &self,
        _path: &str,
        _expected: Option<FileStamp>,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ImageFingerprint, String> {
        Err("Isolated image fingerprinting is unavailable.".into())
    }
    /// Passively inspects a single-disk ZIP/JAR archive inside the B3 Low-IL
    /// restricted streaming worker (zero writes, ordinals preserved).
    fn inspect_archive(
        &self,
        _path: &str,
        _expected: Option<FileStamp>,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ArchiveListing, String> {
        Err("Isolated archive inspection is unavailable.".into())
    }
    /// Streams selected (or all) ZIP/JAR members through a counting CRC32 sink
    /// inside the B3 Low-IL restricted worker without writing files.
    fn verify_archive(
        &self,
        _path: &str,
        _expected: Option<FileStamp>,
        _ordinals: &[u32],
        _expanded_budget: u64,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ArchiveIntegrityReport, String> {
        Err("Isolated archive integrity testing is unavailable.".into())
    }
    /// Creates a new single-disk ZIP archive through private sibling staging
    /// and verifies the ordered manifest + CRC32 before atomic no-replace publish.
    fn create_archive(
        &self,
        _sources: &[(String, String)],
        _destination: &str,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        Err("Archive creation is unavailable.".into())
    }
    /// Extracts reviewed ZIP member ordinals into a fresh destination directory
    /// via isolated streaming, `:Zone.Identifier` propagation, manifest check,
    /// and atomic no-replace publish.
    fn extract_archive(
        &self,
        _archive_path: &str,
        _expected: Option<FileStamp>,
        _ordinals: &[u32],
        _destination: &str,
        _expanded_budget: u64,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        Err("Archive extraction is unavailable.".into())
    }
    /// Runs built-in isolated still-image conversions (`png_to_jpeg`,
    /// `png_to_webp`, `jpeg_to_png`, `jpeg_to_webp`) with independent
    /// post-conversion verification and `:Zone.Identifier` propagation.
    fn convert_images(
        &self,
        _preset: ConversionKind,
        _inputs: &[String],
        _destinations: &[String],
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<ConversionSummary, String> {
        Err("Built-in image conversion is unavailable.".into())
    }
    /// Builds one bounded PDF 1.4 from an ordered image set inside the Low-IL
    /// worker with independent verification and zero partial output on failure.
    fn images_to_pdf(
        &self,
        _ordered_inputs: &[String],
        _destination: &str,
        _cancel: &std::sync::atomic::AtomicBool,
    ) -> Result<(), String> {
        Err("Built-in PDF creation is unavailable.".into())
    }
    /// Reads optional external provider approval store (`FFPRV\0\x01`).
    fn provider_store(&self) -> Result<ffinder_user_profile::providers::ProviderStore, String> {
        Err("Provider settings are unavailable.".into())
    }
    /// Reads the versioned launcher mode store (`FFLNC\0\x01`, defaults to `FullSearch`).
    fn launcher_mode(
        &self,
    ) -> Result<
        (
            ffinder_user_profile::launcher::ShortcutMode,
            Option<&'static str>,
        ),
        String,
    > {
        Ok((
            ffinder_user_profile::launcher::ShortcutMode::FullSearch,
            None,
        ))
    }
    /// Persists the launcher mode in `FFLNC\0\x01` without touching `profile.ffprofile`.
    fn set_launcher_mode(
        &self,
        _mode: ffinder_user_profile::launcher::ShortcutMode,
    ) -> Result<(), String> {
        Err("Launcher mode storage is unavailable.".into())
    }
    /// Lazily enumerates verified zero-arg Start menu `.exe` targets.
    fn list_launch_apps(&self) -> Vec<LaunchAppEntry> {
        Vec::new()
    }
    /// Revalidates shortcut + target `.exe` and launches directly with zero args.
    fn launch_trusted_app(&self, _shortcut_path: &str, _expected_exe: &str) -> Result<(), String> {
        Err("Trusted app launch is unavailable.".into())
    }
    /// Opens an entry from the closed internal `ms-settings:` table.
    fn open_approved_setting(&self, _uri: &str) -> Result<(), String> {
        Err("Windows Settings launch is unavailable.".into())
    }
    /// Returns `true` only when safe to open directly (not executable/script/shortcut/MZ).
    fn can_open_directly(&self, _path: &str) -> bool {
        false
    }
    /// Puts the files and their paths on the clipboard.
    fn copy(&self, paths: &[String]) -> Result<(), String>;
    /// Drags the files until the mouse button is released. Returns at once.
    fn drag(&self, paths: &[String]) -> Result<(), String>;
    /// What is at a path now, without following a link. Fails where there is
    /// nothing. Blocks.
    fn seen(&self, path: &str) -> Result<Seen, String>;
    /// Moves the files to the Recycle Bin and never deletes them for good.
    /// Refuses all of them if one is no longer what was seen. Blocks, and can
    /// show Windows messages.
    fn recycle(&self, items: &[(String, Seen)]) -> Result<(), String>;
    /// A picture of the file, at most about `size` pixels wide and high.
    /// Blocks.
    fn picture(&self, path: &str, size: u32) -> Result<Picture, String>;
    /// Volume and number of an open file. All names of one file share it.
    fn identity(&self, file: &std::fs::File) -> Option<(u64, [u8; 16])>;
}

/// Volume, number and whether it is a folder. `None` where Windows gives no
/// reliable number, so nothing can be compared later.
pub type Seen = Option<(u64, [u8; 16], bool)>;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ExtractionStatus {
    Ok,
    Encrypted,
    Malformed,
    Unsupported,
    TooLarge,
    Empty,
    TimedOut,
    IsolationUnavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DocumentExtraction {
    pub status: ExtractionStatus,
    pub part_label: String,
    pub complete: bool,
    pub excerpt_truncated: bool,
    pub text: String,
    pub detail: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ShortcutStatus {
    /// Local target path definitively exists (no link resolution performed).
    ValidLocal { target: String },
    /// Local drive target definitively does not exist (`NotFound`).
    BrokenLocal { target: String },
    /// Network/UNC, shell-ID-only, denied, offline, reparse, or malformed.
    Unverifiable { reason: String },
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ImageFingerprint {
    pub width: u32,
    pub height: u32,
    pub dhash: u64,
    pub uniform: bool,
    pub thumb_size: [usize; 2],
    pub thumb_rgba: Vec<u8>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveMember {
    pub ordinal: u32,
    pub name: String,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub crc32: u32,
    pub method: u16,
    pub is_dir: bool,
    pub is_symlink_or_special: bool,
    pub unsupported_reason: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveListing {
    pub read_only: bool,
    pub entry_count: usize,
    pub members: Vec<ArchiveMember>,
    pub warnings: Vec<String>,
    pub complete: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum IntegrityStatus {
    Verified,
    Failed,
    Incomplete,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LaunchAppEntry {
    pub display_name: String,
    pub shortcut_path: String,
    pub target_exe: String,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ConversionKind {
    PngToJpeg { quality: u8, matte: [u8; 3] },
    PngToWebp,
    JpegToPng,
    JpegToWebp,
    ImagesToPdf,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ConversionSummary {
    pub completed: Vec<String>,
    pub failed: Vec<(String, String)>,
    pub cancelled: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ArchiveIntegrityReport {
    pub status: IntegrityStatus,
    pub verified_count: usize,
    pub failed_count: usize,
    pub incomplete_count: usize,
    pub expanded_bytes: u64,
    pub raw_bytes_read: u64,
    pub detail: String,
}

pub struct Picture {
    /// Width and height.
    pub size: [usize; 2],
    /// Four bytes per pixel, multiplied by the last one, top row first.
    pub rgba: Vec<u8>,
}

/// Results chosen in addition to the highlighted one. Empty while only one
/// row is chosen. Kept by path, because rows move when the index changes.
#[derive(Default)]
pub(super) struct Marked {
    paths: BTreeSet<String>,
    /// Where a range starts.
    anchor: Option<String>,
}

impl Marked {
    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// Forgets files that are no longer listed.
    pub fn retain(&mut self, rows: &[GuiSearchResult]) {
        if !self.paths.is_empty() {
            let shown: std::collections::HashSet<_> = rows.iter().map(|row| &row.path).collect();
            self.paths.retain(|path| shown.contains(path));
        }
    }
}

impl FFinderGuiState {
    #[must_use]
    pub fn is_selected(&self, index: usize) -> bool {
        if self.marked.paths.is_empty() {
            return self.selected_result == Some(index);
        }
        self.search_results
            .get(index)
            .is_some_and(|row| self.marked.paths.contains(&row.path))
    }

    #[must_use]
    pub fn selected_paths(&self) -> Vec<String> {
        if self.marked.paths.is_empty() {
            return self
                .selected_result_path()
                .map(str::to_owned)
                .into_iter()
                .collect();
        }
        self.marked.paths.iter().cloned().collect()
    }

    #[must_use]
    pub fn selected_count(&self) -> usize {
        match self.marked.paths.len() {
            0 => usize::from(self.selected_result.is_some()),
            count => count,
        }
    }

    /// Adds or removes one row, as Ctrl with a click does.
    pub fn toggle_result(&mut self, index: usize) {
        let Some(path) = self.search_results.get(index).map(|row| row.path.clone()) else {
            return;
        };
        let mut paths: BTreeSet<_> = self.selected_paths().into_iter().collect();
        if paths.remove(&path) {
            self.selected_result = self
                .search_results
                .iter()
                .position(|row| paths.contains(&row.path));
            self.marked.anchor = self.selected_result_path().map(str::to_owned);
        } else {
            paths.insert(path.clone());
            self.selected_result = Some(index);
            self.marked.anchor = Some(path);
        }
        self.marked.paths = paths;
    }

    /// Selects every row from the start of the range, as Shift with a click
    /// does. A start that is no longer loaded is replaced by this row.
    pub fn extend_selection(&mut self, index: usize) {
        if index >= self.search_results.len() {
            return;
        }
        let anchor = self.marked.anchor.take();
        let start = anchor
            .and_then(|path| self.search_results.iter().position(|row| row.path == path))
            .or(self.selected_result)
            .unwrap_or(index);
        self.marked.anchor = Some(self.search_results[start].path.clone());
        self.marked.paths = self.search_results[start.min(index)..=start.max(index)]
            .iter()
            .map(|row| row.path.clone())
            .collect();
        self.selected_result = Some(index);
    }

    /// Runs `action` against the selected results. Does nothing when there
    /// is no selection; a shell failure becomes actionable feedback.
    pub fn activate_selected_result<S: GuiShell + ?Sized>(
        &mut self,
        shell: &mut S,
        action: GuiResultAction,
    ) {
        if self.is_searching {
            return;
        }
        let paths = self.selected_paths();
        let Some(path) = self
            .selected_result_path()
            .or(paths.first().map(String::as_str))
        else {
            return;
        };
        let outcome = match action {
            GuiResultAction::Open if paths.len() > MAX_OPEN => {
                self.last_action_issue =
                    Some(format!("Choose at most {MAX_OPEN} files to open at once."));
                return;
            }
            GuiResultAction::Open => paths.iter().try_for_each(|path| shell.open_file(path)),
            GuiResultAction::OpenContainingFolder => shell.open_containing_folder(path),
            GuiResultAction::CopyPath => shell.copy_text(&paths.join("\n")),
        };
        if outcome.is_ok() && action != GuiResultAction::CopyPath {
            let opened = match action {
                GuiResultAction::Open => paths,
                _ => vec![path.to_owned()],
            };
            self.last_action_issue = None;
            self.remember_opened(&opened);
            return;
        }
        self.last_action_issue = outcome
            .err()
            .map(|error| format!("could not {} {path}: {error}", action.verb()));
    }
}

/// Moving files to the Recycle Bin, from the question to the result.
pub(super) enum Recycle {
    Asking(
        Vec<String>,
        Option<duplicates::Selection>,
        JoinHandle<Result<Vec<Seen>, String>>,
    ),
    Working(Receiver<Result<(), String>>, Vec<String>),
}

impl FFinderGuiApp {
    /// Allows actions that change or share files.
    pub fn enable_file_actions(&mut self, actions: Arc<dyn FileActions>) {
        self.file_actions = Some(actions);
    }

    /// Files that an action may use now, and the way to run it.
    fn action_files(&self) -> Option<(Arc<dyn FileActions>, Vec<String>)> {
        let actions = self.file_actions.clone()?;
        let paths = self.state.selected_paths();
        if paths.is_empty() || self.state.is_searching {
            return None;
        }
        let paths = paths.iter().map(|path| windows_path(path)).collect();
        Some((actions, paths))
    }

    pub(super) fn copy_files(&mut self, ctx: &egui::Context) {
        if self.file_actions.is_none() {
            let mut shell = PlatformGuiShell { ctx };
            self.state
                .activate_selected_result(&mut shell, GuiResultAction::CopyPath);
        } else if let Some((actions, paths)) = self.action_files() {
            self.state.last_action_issue = actions.copy(&paths).err();
        }
    }

    pub(super) fn drag_files(&mut self) {
        if let Some((actions, paths)) = self.action_files() {
            self.state.last_action_issue = actions.drag(&paths).err();
        }
    }

    pub(super) fn ask_to_recycle(&mut self) {
        if self.recycle.is_none()
            && let Some((_, paths)) = self.action_files()
        {
            self.question(paths, None);
        }
    }

    /// Asks before recycling, and notes what each path holds while the user
    /// reads, so that a later replacement is not recycled.
    pub(super) fn question(
        &mut self,
        paths: Vec<String>,
        duplicates: Option<duplicates::Selection>,
    ) {
        let Some(actions) = self.file_actions.clone() else {
            return;
        };
        let asked = paths.clone();
        let seen =
            std::thread::spawn(move || asked.iter().map(|path| actions.seen(path)).collect());
        self.recycle = Some(Recycle::Asking(paths, duplicates, seen));
    }

    /// Runs a choice from the menu of a row that is not a search result.
    pub(super) fn run_row_request(&mut self, ctx: &egui::Context, path: &str, request: RowRequest) {
        let mut shell = PlatformGuiShell { ctx };
        let outcome = match request {
            RowRequest::Shelf
            | RowRequest::AddToShelf
            | RowRequest::Changes(_)
            | RowRequest::Locks => return,
            RowRequest::Pin => {
                self.toggle_pin(path);
                Ok(())
            }
            RowRequest::Action(GuiResultAction::Open) => shell.open_file(path),
            RowRequest::Action(GuiResultAction::OpenContainingFolder) => {
                shell.open_containing_folder(path)
            }
            RowRequest::Action(GuiResultAction::CopyPath) => shell.copy_text(path),
            RowRequest::CopyName => {
                ctx.copy_text(display_name_from_path(path));
                Ok(())
            }
            RowRequest::Copy => match &self.file_actions {
                Some(actions) => actions.copy(&[windows_path(path)]),
                None => Ok(()),
            },
            RowRequest::Recycle => {
                if self.recycle.is_none() {
                    self.question(vec![windows_path(path)], None);
                }
                Ok(())
            }
            RowRequest::Preview => {
                self.open_preview(ctx, path);
                Ok(())
            }
            RowRequest::Space => {
                self.open_space(Some(path.to_owned()));
                Ok(())
            }
            RowRequest::Tags => {
                self.open_tags(vec![path.to_owned()]);
                Ok(())
            }
            RowRequest::Content => {
                self.open_content_search(vec![path.to_owned()], String::new());
                Ok(())
            }
            RowRequest::Compare => {
                self.open_compare(Some(path.to_owned()), None);
                Ok(())
            }
            RowRequest::Archives => {
                self.open_archives(vec![path.to_owned()]);
                Ok(())
            }
            RowRequest::Convert => {
                self.open_conversion(vec![path.to_owned()]);
                Ok(())
            }
        };
        let opened = matches!(
            request,
            RowRequest::Action(GuiResultAction::Open | GuiResultAction::OpenContainingFolder)
        );
        if opened && outcome.is_ok() {
            self.state.remember_opened(&[path.to_owned()]);
        }
        self.state.last_action_issue = outcome.err();
    }

    /// The question before files move to the Recycle Bin, and its outcome.
    pub(super) fn drive_recycle(&mut self, ctx: &egui::Context) {
        match &self.recycle {
            None => {}
            Some(Recycle::Asking(paths, _, seen)) => {
                let ready = seen.is_finished();
                if !ready {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                match recycle_question(ctx, paths, ready) {
                    Some(true) => self.start_recycling(ctx),
                    Some(false) => self.recycle = None,
                    None => {}
                }
            }
            Some(Recycle::Working(result, paths)) => {
                let outcome = match result.try_recv() {
                    Err(TryRecvError::Empty) => return,
                    Err(TryRecvError::Disconnected) => {
                        Err("Moving to the Recycle Bin stopped unexpectedly.".to_owned())
                    }
                    Ok(outcome) => outcome,
                };
                let paths = paths.clone();
                self.recycle = None;
                self.state.marked.clear();
                self.state.last_action_issue = outcome.err();
                if self.state.last_action_issue.is_none() {
                    self.refresh_duplicates(&paths);
                }
                self.reload_affected_spaces(&paths);
            }
        }
    }

    fn start_recycling(&mut self, ctx: &egui::Context) {
        let Some(Recycle::Asking(paths, duplicates, seen)) = self.recycle.take() else {
            return;
        };
        let Some(actions) = self.file_actions.clone() else {
            return;
        };
        let (sender, receiver) = channel();
        let ctx = ctx.clone();
        // Large folders take a while, and Windows can ask a question.
        self.recycle = Some(Recycle::Working(receiver, paths.clone()));
        std::thread::spawn(move || {
            let verified = duplicates.map_or(Ok(()), |selection| {
                selection.verify(&|file| actions.identity(file))
            });
            let outcome = verified.and_then(|()| {
                let seen = seen
                    .join()
                    .map_err(|_| "Checking the items stopped unexpectedly.".to_owned())??;
                actions.recycle(&paths.into_iter().zip(seen).collect::<Vec<_>>())
            });
            let _ = sender.send(outcome);
            ctx.request_repaint();
        });
    }
}

/// Returns the answer once there is one.
fn recycle_question(ctx: &egui::Context, paths: &[String], ready: bool) -> Option<bool> {
    let mut answer = None;
    let modal = egui::Modal::new(egui::Id::new("recycle"));
    let frame = egui::Frame::popup(&ctx.style()).inner_margin(20);
    let modal = modal.frame(frame).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.heading(match paths.len() {
            1 => "Move this item to the Recycle Bin?".to_owned(),
            count => format!("Move {count} items to the Recycle Bin?"),
        });
        for path in paths.iter().take(NAMED_FILES) {
            ui.add(egui::Label::new(path).truncate());
        }
        if paths.len() > NAMED_FILES {
            theme::muted(ui, format!("and {} more", paths.len() - NAMED_FILES));
        }
        theme::muted(ui, "Folders move with everything inside them. You can restore all of it from the Recycle Bin.");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let confirm = theme::primary_button(ui, "Move to Recycle Bin");
            if ui.add_enabled(ready, confirm).clicked()
            {
                answer = Some(true);
            }
            let cancel = ui.button("Cancel");
            // Enter must not confirm by accident.
            if ui.memory(|memory| memory.focused().is_none()) {
                cancel.request_focus();
            }
            if cancel.clicked() {
                answer = Some(false);
            }
        });
    });
    if modal.should_close() {
        answer = answer.or(Some(false));
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn state(names: &[&str]) -> FFinderGuiState {
        let mut state = FFinderGuiState::new();
        state.search_results = names.iter().map(|name| row(name)).collect();
        state
    }

    fn row(name: &str) -> GuiSearchResult {
        row_to_gui_result(&ffinder_query_engine::SearchResultRow::new(
            ffinder_core_model::ItemId::new(1),
            format!("C:/t/{name}"),
        ))
    }

    fn selected(state: &FFinderGuiState) -> Vec<usize> {
        (0..state.search_results.len())
            .filter(|index| state.is_selected(*index))
            .collect()
    }

    #[test]
    fn clicks_with_ctrl_and_shift_select_like_explorer() {
        let mut state = state(&["a", "b", "c", "d", "e"]);
        state.select_result(1);
        assert_eq!(selected(&state), [1]);
        state.toggle_result(3);
        assert_eq!(selected(&state), [1, 3]);
        // A range starts at the last row that was chosen on its own.
        state.extend_selection(4);
        assert_eq!(selected(&state), [3, 4]);
        state.extend_selection(1);
        assert_eq!(selected(&state), [1, 2, 3]);
        state.toggle_result(2);
        assert_eq!(state.selected_paths(), ["C:/t/b", "C:/t/d"]);
        // The highlight leaves an unmarked row, so Enter cannot open it.
        assert_eq!(state.selected_result(), Some(1));
        state.select_next_result();
        assert_eq!(selected(&state), [2]);
        state.select_result(3);
        state.toggle_result(3);
        assert_eq!(state.selected_count(), 0);
        assert!(state.selected_paths().is_empty());
        state.extend_selection(9);
        assert_eq!(state.selected_count(), 0);
    }

    #[test]
    fn a_selection_follows_files_and_forgets_missing_ones() {
        let mut state = state(&["a", "b", "c"]);
        state.select_result(0);
        state.extend_selection(2);
        let rows = vec![row("c"), row("new"), row("a")];
        state.marked.retain(&rows);
        state.search_results = rows;
        assert_eq!(selected(&state), [0, 2]);
        state.clear_results();
        assert_eq!(state.selected_count(), 0);
    }

    #[derive(Default)]
    struct Fake(Mutex<Vec<String>>);

    impl FileActions for Fake {
        fn copy(&self, paths: &[String]) -> Result<(), String> {
            self.0.lock().unwrap().push(format!("copy {paths:?}"));
            Ok(())
        }
        fn drag(&self, paths: &[String]) -> Result<(), String> {
            self.0.lock().unwrap().push(format!("drag {paths:?}"));
            Ok(())
        }
        fn seen(&self, path: &str) -> Result<Seen, String> {
            Ok(Some((path.len() as u64, [1; 16], false)))
        }
        fn recycle(&self, items: &[(String, Seen)]) -> Result<(), String> {
            let paths: Vec<_> = items.iter().map(|(path, _)| path).collect();
            // What reaches the shell is what was noted for that path.
            for (path, seen) in items {
                assert_eq!(*seen, self.seen(path)?);
            }
            self.0.lock().unwrap().push(format!("recycle {paths:?}"));
            Err("in use".into())
        }
        fn picture(&self, _: &str, _: u32) -> Result<Picture, String> {
            Err("none".into())
        }
        fn identity(&self, _: &std::fs::File) -> Option<(u64, [u8; 16])> {
            None
        }
    }

    #[test]
    fn files_are_recycled_only_after_the_answer() {
        #[derive(Clone)]
        struct Offline;
        impl GuiIpcClient for Offline {
            fn send(&mut self, _: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
                Err(GuiServiceError::service_unavailable("offline"))
            }
        }
        let mut app = FFinderGuiApp::with_state(Offline, state(&["a", "b"]));
        let fake = Arc::new(Fake::default());
        let ctx = egui::Context::default();
        app.state.select_result(0);
        app.ask_to_recycle();
        assert!(app.recycle.is_none(), "not available without the shell");
        app.enable_file_actions(fake.clone());
        app.state.extend_selection(1);
        app.ask_to_recycle();

        let press = |app: &mut FFinderGuiApp, key| {
            let events = [true, false].map(|pressed| egui::Event::Key {
                key,
                physical_key: None,
                pressed,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            for events in [vec![], events.to_vec(), vec![]] {
                let input = egui::RawInput {
                    events,
                    ..Default::default()
                };
                let _ = ctx.run(input, |ctx| app.drive_recycle(ctx));
            }
        };
        // Enter reaches the button that keeps the files.
        press(&mut app, egui::Key::Enter);
        assert!(app.recycle.is_none());
        app.ask_to_recycle();
        press(&mut app, egui::Key::Escape);
        assert!(app.recycle.is_none());
        assert!(fake.0.lock().unwrap().is_empty());

        app.ask_to_recycle();
        app.start_recycling(&ctx);
        while app.recycle.is_some() {
            app.drive_recycle(&ctx);
            std::thread::yield_now();
        }
        assert_eq!(app.state.last_action_issue(), Some("in use"));
        assert_eq!(
            *fake.0.lock().unwrap(),
            [r#"recycle ["C:\\t\\a", "C:\\t\\b"]"#]
        );
    }
}
