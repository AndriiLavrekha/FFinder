//! Archive inspector, member-name search, and integrity check UI (ADR 0016).
//!
//! Row identity is strictly `(FileStamp, ordinal)`. Member display strings
//! escape all control characters and BiDi overrides/isolates visibly, and
//! member names are never treated as filesystem paths during inspection or
//! search. Keeps the 8 MiB passive preview independent.

use super::theme::icon;
use super::*;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::Duration;

/// Escapes ASCII/Unicode control characters and BiDi override/isolate/mark
/// code points visibly so deceptive member names cannot spoof display order.
pub(super) fn escape_member_display(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let code = ch as u32;
        let bidi = matches!(
            code,
            0x061C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069
        );
        if ch.is_control() || bidi {
            out.push_str(&format!("[U+{code:04X}]"));
        } else {
            out.push(ch);
        }
    }
    out
}

/// Unique row identity combining the verified container stamp and exact
/// zero-based central-directory ordinal (so duplicate names stay distinct).
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct MemberRowId {
    pub container: FileStamp,
    pub ordinal: u32,
}

impl std::hash::Hash for MemberRowId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.container.volume.hash(state);
        self.container.id.hash(state);
        self.container.created.hash(state);
        self.container.modified.hash(state);
        self.container.size.hash(state);
        self.container.directory.hash(state);
        self.ordinal.hash(state);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ArchiveHit {
    pub container_path: String,
    pub id: MemberRowId,
    pub raw_name: String,
    pub display_name: String,
    pub uncompressed_size: u64,
    pub compressed_size: u64,
    pub is_dir: bool,
    pub read_only: bool,
    pub unsupported_reason: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub(super) struct ArchiveSearchResult {
    pub hits: Vec<ArchiveHit>,
    pub containers_inspected: usize,
    pub container_errors: Vec<(String, String)>,
    pub warnings: Vec<String>,
}

/// Searches decoded relative member names across an explicit list of ZIP/JAR
/// containers using literal case-insensitive substring matching. Never opens
/// nested archives and never indexes contents.
pub(super) fn find_member_names(
    host: &dyn FileActions,
    containers: &[String],
    needle: &str,
    cancel: &AtomicBool,
) -> ArchiveSearchResult {
    let mut out = ArchiveSearchResult::default();
    let needle_folded = needle.trim().to_lowercase();
    let mut total_entries = 0usize;
    for path in containers {
        if cancel.load(Ordering::Relaxed) {
            out.warnings.push("Archive search cancelled.".into());
            break;
        }
        if total_entries >= 4_096 {
            out.warnings.push(
                "Reached the 4,096-entry job limit across selected archives; coverage is incomplete."
                    .into(),
            );
            break;
        }
        let stamp = match host.inspect(path) {
            Ok(s) if !s.directory => s,
            Ok(_) => {
                out.container_errors.push((
                    path.clone(),
                    "Folders cannot be inspected as archives.".into(),
                ));
                continue;
            }
            Err(_) => {
                out.container_errors
                    .push((path.clone(), "Archive is unavailable.".into()));
                continue;
            }
        };
        match host.inspect_archive(path, Some(stamp), cancel) {
            Ok(listing) => {
                out.containers_inspected += 1;
                for w in listing.warnings {
                    out.warnings
                        .push(format!("{}: {w}", display_name_from_path(path)));
                }
                for m in listing.members {
                    total_entries += 1;
                    if total_entries > 4_096 {
                        out.warnings.push(
                            "Reached the 4,096-entry job limit across selected archives; coverage is incomplete."
                                .into(),
                        );
                        return out;
                    }
                    if needle_folded.is_empty() || m.name.to_lowercase().contains(&needle_folded) {
                        out.hits.push(ArchiveHit {
                            container_path: path.clone(),
                            id: MemberRowId {
                                container: stamp,
                                ordinal: m.ordinal,
                            },
                            display_name: escape_member_display(&m.name),
                            raw_name: m.name,
                            uncompressed_size: m.uncompressed_size,
                            compressed_size: m.compressed_size,
                            is_dir: m.is_dir,
                            read_only: listing.read_only,
                            unsupported_reason: m.unsupported_reason,
                        });
                    }
                }
            }
            Err(err) => {
                out.container_errors.push((path.clone(), err));
            }
        }
    }
    out
}

type InspectJob = (u64, Arc<AtomicBool>, Receiver<ArchiveSearchResult>);
type VerifyJob = (
    u64,
    Arc<AtomicBool>,
    Receiver<(String, Result<ArchiveIntegrityReport, String>)>,
);
type WriteJob = (u64, Arc<AtomicBool>, Receiver<Result<String, String>>);

#[derive(Default)]
pub(super) struct ArchiveState {
    open: bool,
    generation: u64,
    containers: Vec<String>,
    filter: String,
    extract_dest: String,
    create_dest: String,
    result: Option<ArchiveSearchResult>,
    verify_report: Option<(String, ArchiveIntegrityReport)>,
    inspect_job: Option<InspectJob>,
    verify_job: Option<VerifyJob>,
    write_job: Option<WriteJob>,
    issue: Option<String>,
    notice: Option<String>,
}

impl ArchiveState {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    fn cancel_jobs(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if let Some((_, cancel, _)) = self.inspect_job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some((_, cancel, _)) = self.verify_job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some((_, cancel, _)) = self.write_job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.issue = None;
        self.notice = None;
    }
}

impl FFinderGuiApp {
    pub(super) fn open_archives(&mut self, paths: Vec<String>) {
        if self.file_actions.is_none() {
            self.state.last_action_issue = Some("Archive tools need Windows file actions.".into());
            return;
        }
        self.archives.cancel_jobs();
        self.archives.open = true;
        self.archives.containers = paths.iter().map(|p| windows_path(p)).collect();
        self.archives.result = None;
        self.archives.verify_report = None;
    }

    pub(super) fn drive_archives(&mut self, ctx: &egui::Context) {
        if let Some((gen_id, _, rx)) = &self.archives.inspect_job {
            match rx.try_recv() {
                Ok(res) => {
                    let matches = *gen_id == self.archives.generation;
                    self.archives.inspect_job = None;
                    if matches {
                        self.archives.result = Some(res);
                        self.archives.issue = None;
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.archives.inspect_job = None;
                    self.archives.issue = Some("Archive inspection stopped unexpectedly.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if let Some((gen_id, _, rx)) = &self.archives.verify_job {
            match rx.try_recv() {
                Ok((path, res)) => {
                    let matches = *gen_id == self.archives.generation;
                    self.archives.verify_job = None;
                    if matches {
                        match res {
                            Ok(report) => self.archives.verify_report = Some((path, report)),
                            Err(err) => self.archives.issue = Some(err),
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.archives.verify_job = None;
                    self.archives.issue = Some("Integrity test stopped unexpectedly.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if let Some((gen_id, _, rx)) = &self.archives.write_job {
            match rx.try_recv() {
                Ok(res) => {
                    let matches = *gen_id == self.archives.generation;
                    self.archives.write_job = None;
                    if matches {
                        match res {
                            Ok(msg) => {
                                self.archives.notice = Some(msg);
                                self.archives.issue = None;
                            }
                            Err(err) => self.archives.issue = Some(err),
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    self.archives.write_job = None;
                    self.archives.issue = Some("Archive write stopped unexpectedly.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if !self.archives.open {
            return;
        }
        let mut close = false;
        let mut run_inspect = false;
        let mut verify_target: Option<String> = None;
        let mut extract_target: Option<(String, Option<FileStamp>, Vec<u32>)> = None;
        let mut run_create = false;
        let mut reveal_path: Option<String> = None;
        let screen = ctx.screen_rect();
        let modal = egui::Modal::new(egui::Id::new("archives_dialog")).show(ctx, |ui| {
            ui.set_width((screen.width() - 48.0).clamp(240.0, 720.0));
            ui.horizontal_wrapped(|ui| {
                accessible(ui.heading("Archives"), "Archives");
                close = ui.button("Close").clicked();
            });
            ui.weak("Single-disk ZIP and read-only JAR. Inspection and integrity checks never write files; unsigned checksums do not prove authenticity.");
            egui::ScrollArea::vertical()
                .id_salt("archives_body")
                .max_height((screen.height() - 120.0).max(80.0))
                .min_scrolled_height((screen.height() - 120.0).max(80.0))
                .show(ui, |ui| {
                    if let Some(issue) = &self.archives.issue {
                        ui.colored_label(ui.visuals().error_fg_color, issue);
                    }
                    if let Some(notice) = &self.archives.notice {
                        ui.label(notice);
                    }
                    let busy = self.archives.inspect_job.is_some()
                        || self.archives.verify_job.is_some()
                        || self.archives.write_job.is_some();
                    ui.add_enabled_ui(!busy, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Find member names");
                            accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.archives.filter)
                                        .hint_text("Literal substring")
                                        .desired_width(180.0),
                                ),
                                "Find member names",
                            );
                            if ui
                                .add_enabled(
                                    !self.archives.containers.is_empty(),
                                    egui::Button::new("Inspect / Search"),
                                )
                                .clicked()
                            {
                                run_inspect = true;
                            }
                        });
                    });
                    if busy && ui.button("Cancel").clicked() {
                        self.archives.cancel_jobs();
                        self.archives.notice = Some("Archive operation cancelled.".into());
                    }
                    if busy {
                        ui.spinner();
                    }
                    if self.archives.containers.is_empty() {
                        ui.weak("Select one or more ZIP/JAR files to inspect.");
                    } else {
                        for c in &self.archives.containers.clone() {
                            ui.horizontal_wrapped(|ui| {
                                ui.add(
                                    egui::Label::new(escape_member_display(
                                        &display_name_from_path(c),
                                    ))
                                    .wrap(),
                                );
                                if ui
                                    .add_enabled(!busy, egui::Button::new("Test integrity"))
                                    .clicked()
                                {
                                    verify_target = Some(c.clone());
                                }
                                if ui.button("Reveal").clicked() {
                                    reveal_path = Some(c.clone());
                                }
                            });
                        }
                    }
                    if !self.archives.containers.is_empty() {
                        ui.separator();
                        ui.add_enabled_ui(!busy, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label("New archive destination");
                                accessible(
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.archives.create_dest)
                                            .hint_text(r"C:\Out\bundle.zip")
                                            .desired_width(190.0),
                                    ),
                                    "New archive destination",
                                );
                                let dest_is_jar = Path::new(self.archives.create_dest.trim())
                                    .extension()
                                    .is_some_and(|e| e.eq_ignore_ascii_case("jar"));
                                if ui
                                    .add_enabled(
                                        !self.archives.create_dest.trim().is_empty() && !dest_is_jar,
                                        egui::Button::new("Create ZIP…"),
                                    )
                                    .clicked()
                                {
                                    run_create = true;
                                }
                            });
                            ui.horizontal_wrapped(|ui| {
                                ui.label("Extract to new folder");
                                accessible(
                                    ui.add(
                                        egui::TextEdit::singleline(&mut self.archives.extract_dest)
                                            .hint_text(r"C:\Out\unpacked")
                                            .desired_width(190.0),
                                    ),
                                    "Extract to new folder",
                                );
                            });
                        });
                    }
                    if let Some((path, report)) = &self.archives.verify_report {
                        ui.separator();
                        let label = match report.status {
                            IntegrityStatus::Verified => "Verified",
                            IntegrityStatus::Failed => "Failed",
                            IntegrityStatus::Incomplete => "Incomplete",
                        };
                        ui.label(format!(
                            "Integrity ({}): {label} · {} verified · {} failed · {} incomplete · {} expanded",
                            escape_member_display(&display_name_from_path(path)),
                            report.verified_count,
                            report.failed_count,
                            report.incomplete_count,
                            size_text(report.expanded_bytes),
                        ));
                        ui.weak(&report.detail);
                    }
                    if let Some(res) = &self.archives.result {
                        ui.separator();
                        for w in &res.warnings {
                            ui.colored_label(ui.visuals().warn_fg_color, w);
                        }
                        for (p, err) in &res.container_errors {
                            ui.colored_label(
                                ui.visuals().error_fg_color,
                                format!(
                                    "{}: {err}",
                                    escape_member_display(&display_name_from_path(p))
                                ),
                            );
                        }
                        if res.hits.is_empty() {
                            ui.weak("No matching archive members.");
                        } else {
                            ui.weak(format!(
                                "{} member match(es) across {} archive(s)",
                                res.hits.len(),
                                res.containers_inspected
                            ));
                            let all_supported =
                                res.hits.iter().all(|h| h.unsupported_reason.is_none());
                            if res.hits.len() > 200 {
                                ui.weak(format!(
                                    "Showing first 200 of {} matching members. Narrow the filter to review before extracting.",
                                    res.hits.len()
                                ));
                            }
                            if res.containers_inspected == 1
                                && !res.hits.iter().any(|h| h.read_only)
                                && all_supported
                                && res.hits.len() <= 200
                                && !self.archives.extract_dest.trim().is_empty()
                                && !busy
                                && ui.button("Extract listed members").clicked()
                            {
                                let first = &res.hits[0];
                                let ords: Vec<u32> = res.hits.iter().map(|h| h.id.ordinal).collect();
                                extract_target = Some((
                                    first.container_path.clone(),
                                    Some(first.id.container),
                                    ords,
                                ));
                            }
                            for hit in res.hits.iter().take(200) {
                                ui.horizontal_wrapped(|ui| {
                                    ui.weak(format!("#{}", hit.id.ordinal));
                                    ui.label(&hit.display_name);
                                    ui.weak(escape_member_display(&display_name_from_path(
                                        &hit.container_path,
                                    )));
                                    ui.weak(if hit.is_dir {
                                        "Folder".to_owned()
                                    } else {
                                        size_text(hit.uncompressed_size)
                                    });
                                    if let Some(reason) = &hit.unsupported_reason {
                                        ui.colored_label(ui.visuals().warn_fg_color, reason);
                                    } else if hit.read_only {
                                        ui.weak("(read-only JAR)");
                                    }
                                });
                            }
                        }
                    }
                });
        });
        if close || modal.should_close() {
            self.archives.cancel_jobs();
            self.archives.open = false;
            return;
        }
        if let Some(path) = reveal_path {
            let mut shell = PlatformGuiShell { ctx };
            if let Err(err) = shell.open_containing_folder(&path) {
                self.archives.issue = Some(err);
            }
        }
        if run_inspect && let Some(host) = self.file_actions.clone() {
            self.archives.cancel_jobs();
            let gen_id = self.archives.generation;
            let containers = self.archives.containers.clone();
            let filter = self.archives.filter.clone();
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("archive-inspect".into())
                .spawn(move || {
                    let res = find_member_names(&*host, &containers, &filter, &flag);
                    let _ = tx.send(res);
                })
                .is_ok()
            {
                self.archives.inspect_job = Some((gen_id, cancel, rx));
            }
        }
        if let Some(path) = verify_target
            && let Some(host) = self.file_actions.clone()
        {
            self.archives.cancel_jobs();
            self.archives.verify_report = None;
            let gen_id = self.archives.generation;
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("archive-verify".into())
                .spawn(move || {
                    let stamp = host.inspect(&path).ok();
                    let res = host.verify_archive(&path, stamp, &[], 4 * 1024 * 1024 * 1024, &flag);
                    let _ = tx.send((path, res));
                })
                .is_ok()
            {
                self.archives.verify_job = Some((gen_id, cancel, rx));
            }
        }
        if let Some((archive_path, stamp, ords)) = extract_target
            && let Some(host) = self.file_actions.clone()
        {
            self.archives.cancel_jobs();
            let gen_id = self.archives.generation;
            let dest = windows_path(self.archives.extract_dest.trim());
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("archive-extract".into())
                .spawn(move || {
                    let res = host
                        .extract_archive(
                            &archive_path,
                            stamp,
                            &ords,
                            &dest,
                            4 * 1024 * 1024 * 1024,
                            &flag,
                        )
                        .map(|()| format!("Extracted {} member(s) cleanly.", ords.len()));
                    let _ = tx.send(res);
                })
                .is_ok()
            {
                self.archives.write_job = Some((gen_id, cancel, rx));
            }
        }
        if run_create && let Some(host) = self.file_actions.clone() {
            self.archives.cancel_jobs();
            let gen_id = self.archives.generation;
            let dest = windows_path(self.archives.create_dest.trim());
            let sources: Vec<(String, String)> = self
                .archives
                .containers
                .iter()
                .map(|p| (p.clone(), display_name_from_path(p)))
                .collect();
            let cancel = Arc::new(AtomicBool::new(false));
            let flag = cancel.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            if std::thread::Builder::new()
                .name("archive-create".into())
                .spawn(move || {
                    let res = host.create_archive(&sources, &dest, &flag).map(|()| {
                        format!("Created verified archive with {} file(s).", sources.len())
                    });
                    let _ = tx.send(res);
                })
                .is_ok()
            {
                self.archives.write_job = Some((gen_id, cancel, rx));
            }
        }
        let _ = icon::FOLDER;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct FakeArchiveHost {
        stamps: HashMap<String, FileStamp>,
        listings: HashMap<String, Result<ArchiveListing, String>>,
    }

    impl FileActions for FakeArchiveHost {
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
                .get(path)
                .copied()
                .ok_or_else(|| "missing".into())
        }
        fn inspect_archive(
            &self,
            path: &str,
            _: Option<FileStamp>,
            _: &AtomicBool,
        ) -> Result<ArchiveListing, String> {
            self.listings
                .get(path)
                .cloned()
                .unwrap_or_else(|| Err("missing".into()))
        }
    }

    #[test]
    fn members_never_become_filesystem_paths() {
        let s1 = FileStamp {
            volume: 1,
            id: [1; 16],
            created: 1,
            modified: 1,
            size: 100,
            directory: false,
        };
        let s2 = FileStamp {
            volume: 1,
            id: [2; 16],
            created: 1,
            modified: 1,
            size: 200,
            directory: false,
        };
        let member = |ordinal, name: &str, is_dir| ArchiveMember {
            ordinal,
            name: name.into(),
            compressed_size: 10,
            uncompressed_size: if is_dir { 0 } else { 20 },
            crc32: 0,
            method: 8,
            is_dir,
            is_symlink_or_special: false,
            unsupported_reason: None,
        };
        let host = FakeArchiveHost {
            stamps: HashMap::from([(r"C:\a\one.zip".into(), s1), (r"C:\a\two.jar".into(), s2)]),
            listings: HashMap::from([
                (
                    r"C:\a\one.zip".into(),
                    Ok(ArchiveListing {
                        read_only: false,
                        entry_count: 3,
                        members: vec![
                            member(0, "docs/", true),
                            member(1, "docs/readme.txt", false),
                            member(2, "docs/readme.txt", false), // repeated name!
                        ],
                        warnings: vec![],
                        complete: true,
                    }),
                ),
                (
                    r"C:\a\two.jar".into(),
                    Ok(ArchiveListing {
                        read_only: true,
                        entry_count: 1,
                        members: vec![member(0, "docs/readme.txt", false)],
                        warnings: vec![],
                        complete: true,
                    }),
                ),
            ]),
        };
        let res = find_member_names(
            &host,
            &[
                r"C:\a\one.zip".into(),
                r"C:\a\two.jar".into(),
                r"C:\a\missing.zip".into(),
            ],
            "README",
            &AtomicBool::new(false),
        );
        assert_eq!(res.containers_inspected, 2);
        assert_eq!(res.container_errors.len(), 1);
        assert_eq!(res.hits.len(), 3);
        // Every row identity is unique despite identical display names.
        let ids: std::collections::HashSet<_> = res.hits.iter().map(|h| &h.id).collect();
        assert_eq!(ids.len(), 3);
        assert!(res.hits[2].read_only);

        // Control and BiDi override characters are visibly escaped.
        let spoof = "safe\u{202E}txt.exe\n\u{2066}hi\u{200F}";
        let escaped = escape_member_display(spoof);
        assert!(escaped.contains("[U+202E]"));
        assert!(escaped.contains("[U+000A]"));
        assert!(escaped.contains("[U+2066]"));
        assert!(escaped.contains("[U+200F]"));

        // Empty filter miss yields empty hits without errors.
        let empty = find_member_names(
            &host,
            &[r"C:\a\one.zip".into()],
            "zzz",
            &AtomicBool::new(false),
        );
        assert!(empty.hits.is_empty());
        assert!(empty.container_errors.is_empty());
    }

    /// The index stores forward slashes, which the checked open refuses.
    #[test]
    fn archive_tools_get_windows_paths_from_a_search_selection() {
        let mut app = FFinderGuiApp::with_state(
            StartupErrorClient {
                error: GuiServiceError::transport("offline"),
            },
            FFinderGuiState::new(),
        );
        app.file_actions = Some(Arc::new(FakeArchiveHost {
            stamps: HashMap::new(),
            listings: HashMap::new(),
        }));
        app.open_archives(vec!["C:/a/one.zip".into()]);
        assert_eq!(app.archives.containers, [r"C:\a\one.zip"]);
    }

    /// A refused second "Create ZIP" still showed that the first one worked.
    #[test]
    fn a_new_operation_clears_the_result_of_the_previous_one() {
        let mut state = ArchiveState {
            notice: Some("Created verified archive with 2 file(s).".into()),
            issue: Some("old problem".into()),
            ..Default::default()
        };
        state.cancel_jobs();
        assert_eq!((state.notice, state.issue), (None, None));
    }

    #[test]
    fn archives_dialog_fits_a_narrow_window() {
        for scale in [1.0, 1.5, 2.0] {
            let mut app = FFinderGuiApp::with_state(
                StartupErrorClient {
                    error: GuiServiceError::transport("offline"),
                },
                FFinderGuiState::new(),
            );
            app.last_refresh_attempt = Some(std::time::Instant::now());
            app.file_actions = Some(Arc::new(FakeArchiveHost {
                stamps: HashMap::new(),
                listings: HashMap::new(),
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
            app.open_archives(vec![r"C:\a\one.zip".into()]);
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
            for label in ["Archives", "Close", "Find member names", "Inspect / Search"] {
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
