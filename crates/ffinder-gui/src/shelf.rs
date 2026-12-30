//! Ordered working references independent of the current search tab.
use super::*;
use ffinder_user_profile::collections::{Action, Catalog, Item, MAX_FILES};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::Duration;

#[derive(Clone)]
struct Row {
    path: String,
    expected: Option<FileStamp>,
    result: Option<Result<FileStamp, String>>,
    accept_first: bool,
}

fn same(a: FileStamp, b: FileStamp) -> bool {
    (a.volume, a.id, a.created, a.directory) == (b.volume, b.id, b.created, b.directory)
}

impl Row {
    fn new(path: String) -> Self {
        Self {
            path: windows_path(&path),
            expected: None,
            result: None,
            accept_first: true,
        }
    }
    fn saved(item: Item) -> Self {
        Self {
            path: item.path,
            expected: item.stamp,
            result: None,
            accept_first: false,
        }
    }
    fn observe(&mut self, found: Result<FileStamp, String>) {
        // Never bind a later replacement after a failed first observation.
        if std::mem::take(&mut self.accept_first) {
            self.expected = found.as_ref().ok().copied();
        }
        self.result = Some(found);
    }
    fn ready(&self) -> bool {
        self.expected.is_some() && self.result == self.expected.map(Ok)
    }
    fn attach(&mut self) {
        if let Some(Ok(stamp)) = self.result {
            self.expected = Some(stamp);
            self.accept_first = false;
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Share {
    Files,
    Paths,
    Drag,
}

fn checked_paths(
    files: Vec<(String, Option<FileStamp>)>,
    mut inspect: impl FnMut(&str) -> Result<FileStamp, String>,
) -> Result<Vec<String>, String> {
    files
        .into_iter()
        .map(|(path, expected)| {
            let current = inspect(&path)?;
            if expected == Some(current) {
                Ok(path)
            } else {
                Err("A shelf item changed. Refresh before sharing.".into())
            }
        })
        .collect()
}

enum Reply {
    Checked(Vec<Result<FileStamp, String>>),
    Catalog(Result<Catalog, String>),
    Share(Result<Vec<String>, String>, Share),
}
struct Job {
    result: Receiver<Reply>,
    cancel: Option<Arc<AtomicBool>>,
}
#[derive(Default)]
pub(super) struct Shelf {
    open: bool,
    rows: Vec<Row>,
    job: Option<Job>,
    catalog: Option<Catalog>,
    name: String,
    saved: bool,
    confirm_clear: bool,
    issue: Option<String>,
    scope: Option<usize>,
}
impl Shelf {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }
    pub(super) fn busy(&self) -> bool {
        self.job.is_some()
    }
    pub(super) fn len(&self) -> usize {
        self.rows.len()
    }
    pub(super) fn current_items(&self) -> Vec<(String, Option<FileStamp>)> {
        self.files()
    }
    #[cfg(test)]
    pub(super) fn close_for_test(&mut self) {
        self.open = false;
    }
    fn add(&mut self, paths: Vec<String>) -> Result<(), String> {
        let mut known: std::collections::HashSet<_> =
            self.rows.iter().map(|r| r.path.clone()).collect();
        let adds: Vec<_> = paths
            .into_iter()
            .map(|p| windows_path(&p))
            .filter(|p| known.insert(p.clone()))
            .collect();
        if self.rows.len() + adds.len() > MAX_FILES {
            return Err("Keep up to 1,000 items on the shelf.".into());
        }
        self.rows.extend(adds.into_iter().map(Row::new));
        self.scope = None;
        Ok(())
    }
    #[cfg(test)]
    fn paths(&self) -> Vec<&str> {
        self.rows.iter().map(|r| r.path.as_str()).collect()
    }
    fn reorder(&mut self, from: usize, to: usize) {
        let selected = self.scope.map(|i| self.rows[i].path.clone());
        let row = self.rows.remove(from);
        self.rows.insert(to, row);
        self.scope = selected.and_then(|path| self.rows.iter().position(|row| row.path == path));
    }
    pub(super) fn remap(&mut self, map: &[(String, String, FileStamp)]) {
        for row in &mut self.rows {
            if let Some((_, new, _)) = map.iter().find(|(old, _, id)| {
                row.path == windows_path(old) && row.expected.is_some_and(|stamp| same(stamp, *id))
            }) {
                row.path = windows_path(new);
                row.result = None;
            }
        }
    }
    fn run(
        &mut self,
        host: Arc<dyn FileActions>,
        cancellable: bool,
        task: impl FnOnce(&dyn FileActions, &AtomicBool) -> Reply + Send + 'static,
    ) {
        if self.busy() {
            return;
        }
        // Each job owns a unique terminal channel. No shared queue can
        // deliver a completion to a newer selection.
        let (tx, result) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let cancel = cancellable.then(|| stop.clone());
        self.issue = None;
        match std::thread::Builder::new()
            .name("file-shelf".into())
            .spawn(move || {
                let _ = tx.send(task(&*host, &stop));
            }) {
            Ok(_) => self.job = Some(Job { result, cancel }),
            Err(error) => self.issue = Some(error.to_string()),
        }
    }
    fn check(&mut self, host: Arc<dyn FileActions>) {
        let paths: Vec<_> = self.rows.iter().map(|r| r.path.clone()).collect();
        self.run(host, true, move |host, stop| {
            Reply::Checked(
                paths
                    .iter()
                    .take_while(|_| !stop.load(Ordering::Relaxed))
                    .map(|p| host.inspect(p))
                    .collect(),
            )
        });
    }
    fn files(&self) -> Vec<(String, Option<FileStamp>)> {
        self.rows
            .iter()
            .enumerate()
            .filter(|(i, _)| self.scope.is_none_or(|n| n == *i))
            .map(|(_, r)| (r.path.clone(), r.expected))
            .collect()
    }
    fn ready(&self) -> bool {
        let mut rows = self
            .rows
            .iter()
            .enumerate()
            .filter(|(i, _)| self.scope.is_none_or(|n| n == *i))
            .map(|(_, r)| r);
        rows.next().is_some_and(Row::ready) && rows.all(Row::ready)
    }
}

#[derive(Clone, Copy)]
enum Command {
    Check,
    Save,
    Catalog,
    Load(u64),
    Rename(u64),
    Delete(u64),
    ClearSaved,
    Share(Share),
    Change(ChangeKind),
    Locks,
    Edit(usize, Option<usize>),
}

impl FFinderGuiApp {
    pub(super) fn open_shelf(&mut self, paths: Vec<String>) {
        if self.file_actions.is_none() {
            self.state.last_action_issue = Some("The shelf needs Windows file actions.".into());
            return;
        }
        if self.shelf.busy() {
            return;
        }
        self.shelf.open = true;
        self.shelf.saved = false;
        self.shelf.confirm_clear = false;
        self.shelf.issue = None;
        match self.shelf.add(paths) {
            Ok(()) if self.shelf.len() > 0 => {
                if let Some(host) = self.file_actions.clone() {
                    self.shelf.check(host);
                }
            }
            Ok(()) => {}
            Err(reason) => self.shelf.issue = Some(reason),
        }
    }
    pub(super) fn drive_shelf(&mut self, ctx: &egui::Context) {
        let Some(host) = self.file_actions.clone() else {
            return;
        };
        let shelf = &mut self.shelf;
        if let Some(job) = &shelf.job {
            let cancelled = job
                .cancel
                .as_ref()
                .is_some_and(|flag| flag.load(Ordering::Relaxed));
            match job.result.try_recv() {
                Ok(_) if cancelled => {
                    shelf.job = None;
                    shelf.issue = Some("Check cancelled.".into());
                }
                Ok(reply) => {
                    shelf.job = None;
                    match reply {
                        Reply::Checked(stamps) => {
                            for (row, stamp) in shelf.rows.iter_mut().zip(stamps) {
                                row.observe(stamp)
                            }
                        }
                        Reply::Catalog(Ok(catalog)) => shelf.catalog = Some(catalog),
                        Reply::Catalog(Err(reason)) => {
                            shelf.issue = Some(reason);
                            shelf.catalog = None;
                        }
                        Reply::Share(Ok(paths), kind) => {
                            // The shell clipboard and timer-based drag run on the window thread.
                            let result = match kind {
                                Share::Files => host.copy(&paths),
                                Share::Paths => {
                                    PlatformGuiShell { ctx }.copy_text(&paths.join("\r\n"))
                                }
                                Share::Drag if ctx.input(|i| i.pointer.primary_down()) => {
                                    host.drag(&paths)
                                }
                                Share::Drag => {
                                    Err("Hold the mouse button until the drag starts.".into())
                                }
                            };
                            shelf.issue = result.err();
                            if kind == Share::Drag && shelf.issue.is_none() {
                                shelf.open = false;
                            }
                        }
                        Reply::Share(Err(reason), _) => shelf.issue = Some(reason),
                    }
                }
                Err(TryRecvError::Disconnected) => {
                    shelf.job = None;
                    shelf.issue = Some("The shelf operation stopped.".into());
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(40)),
            }
        }
        if !shelf.open {
            return;
        }
        let mut command = None;
        let mut close = false;
        let screen = ctx.screen_rect();
        let dialog = egui::Modal::new(egui::Id::new("file_shelf")).show(ctx, |ui| {
            ui.set_width((screen.width() - 48.0).clamp(240.0, 720.0));
            ui.horizontal_wrapped(|ui| {
                ui.heading("File shelf");
                ui.weak(format!("{} items", shelf.rows.len()));
                if let Some(job) = &shelf.job {
                    if let Some(stop) = &job.cancel
                        && ui.button("Cancel").clicked()
                    {
                        stop.store(true, Ordering::Relaxed);
                    }
                    ui.spinner();
                } else {
                    close = ui.button("Close").clicked();
                }
            });

            egui::ScrollArea::vertical()
                .id_salt("shelf_body")
                .max_height((screen.height() - 104.0).max(70.0))
                .min_scrolled_height((screen.height() - 104.0).max(70.0))
                .show(ui, |ui| {
                    if let Some(reason) = &shelf.issue {
                        ui.colored_label(ui.visuals().error_fg_color, reason);
                    }
                    ui.add_enabled_ui(!shelf.busy(), |ui| {
                        ui.horizontal_wrapped(|ui| {
                            if ui.selectable_label(!shelf.saved, "Current").clicked() {
                                shelf.saved = false;
                            }
                            if ui
                                .selectable_label(shelf.saved, "Saved collections")
                                .clicked()
                            {
                                shelf.saved = true;
                                command = Some(Command::Catalog);
                            }
                            if !shelf.saved
                                && !shelf.rows.is_empty()
                                && ui.button("Refresh").clicked()
                            {
                                command = Some(Command::Check);
                            }
                        });
                        if shelf.saved {
                            command = collections_panel(shelf, ui).or(command);
                        } else {
                            command = current_panel(shelf, ui).or(command);
                        }
                    });
                });
            if !shelf.saved
                && shelf.ready()
                && !shelf.busy()
                && ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::F2))
            {
                command = Some(Command::Change(ChangeKind::Rename));
            }
        });
        if close || dialog.should_close() {
            if let Some(job) = &shelf.job {
                if let Some(stop) = &job.cancel {
                    stop.store(true, Ordering::Relaxed);
                }
            } else {
                shelf.open = false;
            }
            return;
        }
        match command {
            Some(Command::Check) => shelf.check(host),
            Some(Command::Catalog) => {
                shelf.confirm_clear = false;
                shelf.run(host, false, |host, _| {
                    Reply::Catalog(host.collections(None))
                });
            }
            Some(Command::Load(id)) => {
                if let Some(c) = shelf
                    .catalog
                    .as_ref()
                    .and_then(|cat| cat.items.iter().find(|c| c.id == id))
                {
                    shelf.rows = c.files.clone().into_iter().map(Row::saved).collect();
                    shelf.scope = None;
                    shelf.saved = false;
                    shelf.check(host);
                }
            }
            Some(Command::Save | Command::Rename(_) | Command::Delete(_) | Command::ClearSaved) => {
                let Some(c) = &shelf.catalog else {
                    return;
                };
                let action = match command.unwrap() {
                    Command::Save => Action::Save(
                        shelf.name.trim().into(),
                        shelf
                            .rows
                            .iter()
                            .map(|r| Item {
                                path: r.path.clone(),
                                stamp: r.expected,
                            })
                            .collect(),
                    ),
                    Command::Rename(id) => Action::Rename(id, shelf.name.trim().into()),
                    Command::Delete(id) => Action::Delete(id),
                    _ => Action::Clear,
                };
                let edit = c.edit(action);
                shelf.confirm_clear = false;
                shelf.run(host, false, move |host, _| {
                    Reply::Catalog(host.collections(Some(edit)))
                });
            }
            Some(Command::Share(drag)) => {
                let files = shelf.files();
                shelf.run(host, true, move |host, stop| {
                    Reply::Share(
                        checked_paths(files, |path| {
                            if stop.load(Ordering::Relaxed) {
                                return Err("Check cancelled.".into());
                            }
                            host.inspect(path)
                        }),
                        drag,
                    )
                });
            }
            Some(Command::Change(kind)) => {
                let files = shelf.files();
                shelf.open = false;
                self.start_changes(kind, files);
            }
            Some(Command::Locks) => {
                if let [(path, stamp)] = shelf.files().as_slice() {
                    let path = path.clone();
                    let stamp = *stamp;
                    shelf.open = false;
                    self.show_locks(path, stamp);
                }
            }
            Some(Command::Edit(i, Some(to))) => shelf.reorder(i, to),
            Some(Command::Edit(i, None)) => {
                shelf.rows.remove(i);
                shelf.scope = None;
            }
            None => {}
        }
        if self.shelf.busy() {
            ctx.request_repaint_after(Duration::from_millis(32));
        }
    }
}
fn collections_panel(shelf: &mut Shelf, ui: &mut egui::Ui) -> Option<Command> {
    let mut command = None;
    ui.weak("Saved collections keep unencrypted paths on this PC. Loading replaces the current shelf with a copy. Removing a collection leaves the files in place.");
    ui.horizontal_wrapped(|ui| {
        accessible(
            ui.add(
                egui::TextEdit::singleline(&mut shelf.name)
                    .hint_text("Collection name")
                    .desired_width(180.0),
            ),
            "Collection name",
        );
        if ui
            .add_enabled(
                !shelf.rows.is_empty() && !shelf.name.trim().is_empty() && shelf.catalog.is_some(),
                egui::Button::new("Save current shelf"),
            )
            .clicked()
        {
            command = Some(Command::Save);
        }
        if ui.button("Reload").clicked() {
            command = Some(Command::Catalog);
        }
    });

    if let Some(catalog) = &shelf.catalog {
        if catalog.items.is_empty() {
            ui.label("No saved collections.");
        }
        for item in &catalog.items {
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{} · {}", item.name, item.files.len()));
                if accessible(ui.button("Load"), &format!("Load {}", item.name)).clicked() {
                    command = Some(Command::Load(item.id));
                }
                if ui
                    .add_enabled(
                        !shelf.name.trim().is_empty(),
                        egui::Button::new("Use new name"),
                    )
                    .clicked()
                {
                    command = Some(Command::Rename(item.id));
                }
                if accessible(ui.button("Forget"), &format!("Forget {}", item.name)).clicked() {
                    command = Some(Command::Delete(item.id));
                }
            });
        }
        if !catalog.items.is_empty() {
            if shelf.confirm_clear {
                if ui.button("Confirm clearing saved collections").clicked() {
                    command = Some(Command::ClearSaved);
                    shelf.confirm_clear = false;
                }
                if ui.button("Cancel").clicked() {
                    shelf.confirm_clear = false;
                }
            } else if ui.button("Clear saved collections…").clicked() {
                shelf.confirm_clear = true;
            }
        }
    }

    command
}

fn current_panel(shelf: &mut Shelf, ui: &mut egui::Ui) -> Option<Command> {
    let mut command = None;
    let ready = shelf.ready();
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(shelf.scope.is_none(), "Use all")
            .clicked()
        {
            shelf.scope = None;
        }
        if ready {
            for (label, cmd) in [
                ("Copy files", Command::Share(Share::Files)),
                ("Copy paths", Command::Share(Share::Paths)),
                ("Copy to…", Command::Change(ChangeKind::Copy)),
                ("Move to…", Command::Change(ChangeKind::Move)),
                ("Rename…", Command::Change(ChangeKind::Rename)),
            ] {
                if ui.button(label).clicked() {
                    command = Some(cmd);
                }
            }
            if drag_button(ui).drag_started_by(egui::PointerButton::Primary) {
                command = Some(Command::Share(Share::Drag));
            }
        } else if !shelf.rows.is_empty() {
            ui.weak("Refresh and resolve unavailable items before using this selection.");
        }
        if shelf.scope.is_some() && ready && ui.button("What's using this?").clicked() {
            command = Some(Command::Locks);
        }
        if !shelf.rows.is_empty() && ui.button("Clear shelf").clicked() {
            shelf.rows.clear();
            shelf.scope = None;
        }
    });
    if ready {
        ui.weak("Copy and drag share paths with other apps. Files at those paths may change.");
    }
    if shelf.rows.is_empty() {
        ui.weak("Add files from a result's menu or Tools.");
    }

    let len = shelf.rows.len();
    for (i, row) in shelf.rows.iter_mut().enumerate() {
        ui.push_id(i, |ui| {
            ui.separator();
            ui.horizontal_wrapped(|ui| {
                let kind = match &row.result {
                    Some(Ok(s)) if s.directory => "Folder",
                    Some(Ok(_)) => "File",
                    _ => "Unchecked",
                };
                ui.weak(format!("{} · {kind}", i + 1));
                if ui
                    .selectable_label(shelf.scope == Some(i), display_name_from_path(&row.path))
                    .on_hover_text(&row.path)
                    .clicked()
                {
                    shelf.scope = Some(i);
                }
                if i > 0 && accessible(ui.button("↑"), "Move item up").clicked() {
                    command = Some(Command::Edit(i, Some(i - 1)));
                }
                if i + 1 < len && accessible(ui.button("↓"), "Move item down").clicked() {
                    command = Some(Command::Edit(i, Some(i + 1)));
                }
                if ui.button("Remove").clicked() {
                    command = Some(Command::Edit(i, None));
                }
            });
            ui.add(egui::Label::new(egui::RichText::new(&row.path).weak()).truncate())
                .on_hover_text(&row.path);
            match &row.result {
                Some(Ok(_)) if !row.ready() => {
                    ui.label("File changed or identity is unknown.");
                    if ui.button("Attach current file").clicked() {
                        row.attach();
                    }
                }
                Some(Err(error)) => {
                    ui.colored_label(ui.visuals().warn_fg_color, error);
                }
                None => {
                    ui.weak("File needs checking.");
                }
                _ => {}
            }
        });
    }

    command
}

fn drag_button(ui: &mut egui::Ui) -> egui::Response {
    ui.add(egui::Button::new("Drag files").sense(egui::Sense::click_and_drag()))
        .on_hover_cursor(egui::CursorIcon::Grab)
        .on_hover_text("Hold and drag to another app to copy or link")
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn drag_requires_mouse_motion_and_starts_once() {
        let ctx = egui::Context::default();
        let frame = |events| {
            let mut center = egui::Pos2::ZERO;
            let mut started = false;
            let _ = ctx.run(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        let response = drag_button(ui);
                        center = response.rect.center();
                        started |= response.drag_started_by(egui::PointerButton::Primary);
                    });
                },
            );
            (center, started)
        };
        let (pos, _) = frame(vec![]);
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        assert!(!frame(vec![egui::Event::PointerMoved(pos), press(true)]).1);
        assert!(!frame(vec![press(false)]).1);
        assert!(!frame(vec![press(true)]).1);
        assert!(frame(vec![egui::Event::PointerMoved(pos + egui::vec2(24., 0.))]).1);
        assert!(!frame(vec![egui::Event::PointerMoved(pos + egui::vec2(36., 0.))]).1);
    }

    fn stamp(n: u8) -> FileStamp {
        FileStamp {
            volume: 3,
            id: [n; 16],
            created: 1,
            modified: 2,
            size: 3,
            directory: false,
        }
    }
    #[test]
    fn shelf_survives_tab_changes_without_touching_files() {
        let mut shelf = Shelf::default();
        shelf.add(vec!["C:/A".into(), "C:/B".into()]).unwrap();
        shelf.open = false;
        shelf.add(vec!["C:/B".into(), "C:/C".into()]).unwrap();
        assert_eq!(shelf.paths(), [r"C:\A", r"C:\B", r"C:\C"]);
        shelf.reorder(2, 0);
        shelf.rows.remove(2);
        assert_eq!(shelf.paths(), [r"C:\C", r"C:\A"]);
        shelf.rows.clear();
        assert!(shelf.paths().is_empty());
    }
    #[test]
    fn replacement_and_unknown_identity_require_explicit_reattachment() {
        let mut row = Row::new("C:/A".into());
        row.observe(Ok(stamp(1)));
        assert!(row.ready());
        row.observe(Ok(stamp(2)));
        assert!(!row.ready());
        row.attach();
        assert!(row.ready());
        row.observe(Err("Access denied".into()));
        assert!(!row.ready());
        let mut saved = Row::saved(Item {
            path: "C:/B".into(),
            stamp: None,
        });
        saved.observe(Ok(stamp(1)));
        assert!(!saved.ready());
    }
    #[test]
    fn denied_first_check_does_not_authorize_later_replacement() {
        let mut row = Row::new("C:/A".into());
        row.observe(Err("denied".into()));
        row.observe(Ok(stamp(1)));
        assert!(!row.ready());
        row.attach();
        assert!(row.ready());
        let mut changed = stamp(1);
        changed.modified += 1;
        row.observe(Ok(changed));
        assert!(!row.ready());
    }

    #[test]
    fn sharing_is_all_or_nothing_in_shelf_order() {
        let mut shelf = Shelf::default();
        shelf
            .add(vec!["C:/a".into(), "C:/A".into(), "C:/other".into()])
            .unwrap();
        shelf.reorder(2, 0);
        for row in &mut shelf.rows {
            row.observe(Ok(stamp(1)));
        }
        let actual = checked_paths(shelf.files(), |_| Ok(stamp(1))).unwrap();
        assert_eq!(actual, [r"C:\other", r"C:\a", r"C:\A"]);
        assert!(
            checked_paths(shelf.files(), |path| if path == r"C:\a" {
                Err("denied".into())
            } else {
                Ok(stamp(1))
            })
            .is_err()
        );
        assert!(checked_paths(shelf.files(), |_| Ok(stamp(2))).is_err());
        assert!(
            shelf
                .add((0..MAX_FILES).map(|i| format!("C:/{i}")).collect())
                .is_err()
        );
        assert_eq!(shelf.len(), 3);
    }

    #[test]
    fn remap_is_simultaneous_and_only_updates_verified_sources() {
        let mut shelf = Shelf::default();
        shelf.add(vec!["a".into(), "b".into(), "c".into()]).unwrap();
        for (i, row) in shelf.rows.iter_mut().enumerate() {
            row.observe(Ok(stamp(i as u8 + 1)));
        }
        shelf.remap(&[
            ("a".into(), "b".into(), stamp(1)),
            ("b".into(), "a".into(), stamp(2)),
            ("c".into(), "d".into(), stamp(4)),
        ]);
        assert_eq!(shelf.paths(), ["b", "a", "c"]);
    }
}
