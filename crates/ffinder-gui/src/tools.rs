//! The palette borrows the result menu's commands and freezes its selection.
use super::search_view::{ROW_ACTIONS, RowRequest};
use super::theme::{self, icon};
use super::*;

type QueryScopeJob = (
    RowRequest,
    std::sync::Arc<std::sync::atomic::AtomicBool>,
    std::sync::mpsc::Receiver<Result<Vec<String>, String>>,
);

pub(super) struct Palette {
    paths: Vec<String>,
    shelf_items: Vec<(String, Option<FileStamp>)>,
    current_query: String,
    warning: Option<&'static str>,
    generation: Option<SnapshotGeneration>,
    folder: bool,
    query: String,
    highlight: usize,
    focus: bool,
    return_to_box: bool,
    pin: bool,
    scope_picker: Option<RowRequest>,
    folder_input: String,
    scope_issue: Option<String>,
    query_scope_job: Option<QueryScopeJob>,
}

enum PaletteOutcome {
    None,
    Action(RowRequest),
    UseShelf(RowRequest, Vec<(String, Option<FileStamp>)>),
    UseFolder(RowRequest, String),
    UseQuery(RowRequest),
}

impl Palette {
    fn can_use_shelf(&self, action: RowRequest) -> bool {
        if self.shelf_items.is_empty() {
            return false;
        }
        match action {
            RowRequest::Changes(ChangeKind::Copy) => self.shelf_items.len() <= 1000,
            RowRequest::Changes(ChangeKind::Rename | ChangeKind::Move) => {
                self.shelf_items.len() <= 1000
                    && self
                        .shelf_items
                        .iter()
                        .any(|(_, stamp)| !stamp.is_some_and(|s| s.directory))
            }
            RowRequest::Locks => {
                self.shelf_items.len() == 1 && self.shelf_items[0].1.is_some_and(|s| !s.directory)
            }
            _ => false,
        }
    }

    fn can_choose_folder(&self, action: RowRequest) -> bool {
        matches!(action, RowRequest::Changes(ChangeKind::Copy))
    }

    fn can_use_current_query(&self, action: RowRequest) -> bool {
        !self.current_query.trim().is_empty()
            && matches!(
                action,
                RowRequest::Changes(ChangeKind::Copy | ChangeKind::Rename | ChangeKind::Move)
            )
            && matches!(
                ffinder_query_engine::split_client_query(&self.current_query),
                ffinder_query_engine::ClientQuerySplit::Ordinary
            )
    }

    fn needs_scope_picker(&self, action: RowRequest) -> bool {
        self.paths.is_empty()
            && self.warning.is_none()
            && (self.can_use_shelf(action)
                || self.can_choose_folder(action)
                || self.can_use_current_query(action))
    }

    pub(super) fn open_scope_picker(&mut self, action: RowRequest) {
        self.scope_picker = Some(action);
        self.scope_issue = None;
        self.focus = true;
    }

    fn validate_scope_folder(&self, raw: &str) -> Result<String, String> {
        if raw.trim().is_empty() {
            return Err("Enter a local folder path.".into());
        }
        let normalized = windows_path(raw);
        let bytes = normalized.as_bytes();
        if !bytes.first().is_some_and(u8::is_ascii_alphabetic)
            || bytes.get(1..3) != Some(b":\\")
            || normalized.contains(['"', '\r', '\n', '\0'])
        {
            return Err("Enter a local drive folder path such as C:\\Projects.".into());
        }
        let trimmed_end = normalized.trim_end_matches('\\');
        if trimmed_end.len() <= 2 {
            return Err("Choose a folder, not an entire drive root.".into());
        }
        if trimmed_end.encode_utf16().count() > 259 {
            return Err("Choose a local drive path up to 259 UTF-16 units.".into());
        }
        for component in trimmed_end[3..].split('\\') {
            validate_file_name(component)?;
        }
        #[cfg(windows)]
        if let Some(local) = dirs::data_local_dir() {
            let candidate = fold_name(trimmed_end);
            for dir in [local.join("FFinder"), local.join(r"Programs\FFinder")] {
                let protected = fold_name(&windows_path(&dir.to_string_lossy()));
                if candidate == protected
                    || candidate.starts_with(&format!("{protected}\\"))
                    || protected.starts_with(&format!("{candidate}\\"))
                {
                    return Err("FFinder's own data folders cannot be selected here.".into());
                }
            }
        }
        Ok(trimmed_end.to_owned())
    }

    fn disabled(&self, action: RowRequest, shell: bool) -> Option<&'static str> {
        use RowRequest::*;
        let n = self.paths.len();
        if matches!(
            action,
            Shelf
                | Tags
                | Content
                | Compare
                | Archives
                | Convert
                | Changes(ChangeKind::Undo | ChangeKind::Finish)
        ) {
            return (!shell).then_some("Needs Windows file actions");
        }
        if action == Space && n == 0 {
            return None;
        }
        if let Some(reason) = self.warning {
            return Some(reason);
        }
        if n == 0 {
            if matches!(action, Changes(_) | Locks) && !shell {
                return Some("Needs Windows file actions");
            }
            if self.can_use_shelf(action)
                || self.can_choose_folder(action)
                || self.can_use_current_query(action)
            {
                return None;
            }
            return Some("Select a result first");
        }
        match action {
            Copy | Recycle | AddToShelf | Changes(_) | Locks if !shell => {
                Some("Needs Windows file actions")
            }
            Archives | Convert if self.folder => Some("Select files"),
            Action(GuiResultAction::Open) if n > 20 => Some("Select at most 20 files"),
            Pin | CopyName | Action(GuiResultAction::OpenContainingFolder) if n > 1 => {
                Some("Select one result")
            }
            Preview if self.folder || n > 1 => Some("Select one file"),
            Locks if self.folder || n > 1 => Some("Select one file"),
            Changes(ChangeKind::Rename | ChangeKind::Move) if self.folder => Some("Select files"),
            Space if !self.folder || n > 1 => Some("Select one folder"),
            _ => None,
        }
    }

    fn render(&mut self, ctx: &egui::Context, shell: bool) -> (PaletteOutcome, bool) {
        let mut outcome = PaletteOutcome::None;
        let mut close = false;
        let screen = ctx.screen_rect().size();
        let popup = egui::Modal::new(egui::Id::new("tools_palette")).show(ctx, |ui| {
            ui.set_width((screen.x - 68.0).clamp(240.0, 480.0));
            ui.horizontal(|ui| {
                let heading = if self.scope_picker.is_some() {
                    "Choose scope"
                } else {
                    "Tools"
                };
                accessible(ui.heading(heading), heading);
                let title = if self.scope_picker.is_some() {
                    String::new()
                } else {
                    match self.paths.as_slice() {
                        [] => self.warning.unwrap_or("No selection").to_owned(),
                        [path] => display_name_from_path(path),
                        many => format!("{} selected", many.len()),
                    }
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = theme::show_icon_button(ui, icon::CLEAR, "Close tools").clicked();
                    if !title.is_empty() {
                        ui.add(egui::Label::new(egui::RichText::new(title).weak()).truncate());
                    }
                });
            });
            if let Some(target_action) = self.scope_picker {
                let action_name = ROW_ACTIONS
                    .iter()
                    .find(|(_, _, _, a)| *a == target_action)
                    .map_or("Action", |(_, name, _, _)| *name);
                ui.label(format!("{action_name} · Choose an explicit source:"));
                egui::ScrollArea::vertical()
                    .max_height((screen.y - 164.0).max(108.0))
                    .show(ui, |ui| {
                        if self.can_use_shelf(target_action) {
                            let label = if self.shelf_items.len() == 1 {
                                "Use shelf (1 item)".to_owned()
                            } else {
                                format!("Use shelf ({} items)", self.shelf_items.len())
                            };
                            let button = accessible(ui.button(&label), &label);
                            if std::mem::take(&mut self.focus) {
                                button.request_focus();
                            }
                            if button.clicked() {
                                outcome = PaletteOutcome::UseShelf(
                                    target_action,
                                    self.shelf_items.clone(),
                                );
                            }
                        }
                        if self.can_use_current_query(target_action) {
                            let busy = self.query_scope_job.is_some();
                            let label = if busy {
                                "Collecting current query…"
                            } else {
                                "Use current query"
                            };
                            let button = accessible(
                                ui.add_enabled(!busy, egui::Button::new(label)),
                                "Use current query",
                            );
                            if button.clicked() {
                                outcome = PaletteOutcome::UseQuery(target_action);
                            }
                        }
                        if self.can_choose_folder(target_action) {
                            ui.add_space(4.0);
                            ui.label("Folder path");
                            let field = accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.folder_input)
                                        .hint_text(r"C:\Projects\Demo")
                                        .desired_width(f32::INFINITY),
                                ),
                                "Folder path",
                            );
                            if std::mem::take(&mut self.focus) {
                                field.request_focus();
                            }
                            let enter = field.lost_focus()
                                && ui.input(|input| input.key_pressed(egui::Key::Enter));
                            let submit = ui
                                .add_enabled(
                                    !self.folder_input.trim().is_empty(),
                                    egui::Button::new("Continue with folder"),
                                )
                                .clicked()
                                || enter;
                            if submit {
                                match self.validate_scope_folder(&self.folder_input) {
                                    Ok(folder) => {
                                        outcome = PaletteOutcome::UseFolder(target_action, folder);
                                    }
                                    Err(err) => self.scope_issue = Some(err),
                                }
                            }
                        }
                        if let Some(issue) = &self.scope_issue {
                            ui.colored_label(ui.visuals().warn_fg_color, issue);
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button("Back").clicked() {
                                self.scope_picker = None;
                                self.scope_issue = None;
                                self.focus = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    });
                return;
            }
            if self.pin {
                ui.label("Change this bookmark in your saved files?");
                ui.add(egui::Label::new(windows_path(&self.paths[0])).wrap());
                ui.horizontal(|ui| {
                    let cancel = ui.button("Cancel");
                    if std::mem::take(&mut self.focus) {
                        cancel.request_focus();
                    }
                    close |= cancel.clicked();
                    if ui.button("Pin or unpin").clicked() {
                        outcome = PaletteOutcome::Action(RowRequest::Pin);
                    }
                });
                return;
            }
            let response = accessible(
                ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Find an action")
                        .desired_width(f32::INFINITY)
                        .margin(egui::vec2(8.0, 6.0)),
                ),
                "Find an action",
            );
            if std::mem::take(&mut self.focus) {
                response.request_focus();
            }
            let needle = self.query.trim().to_lowercase();
            let choices: Vec<_> = ROW_ACTIONS
                .iter()
                .copied()
                .filter(|(_, name, _, action)| {
                    let name = if *action == RowRequest::Space && self.paths.is_empty() {
                        "Disk space"
                    } else {
                        *name
                    };
                    name.to_lowercase().contains(&needle)
                })
                .collect();
            let enabled: Vec<_> = choices
                .iter()
                .enumerate()
                .filter(|(_, (_, _, _, action))| self.disabled(*action, shell).is_none())
                .map(|(i, _)| i)
                .collect();
            if response.changed() || self.highlight >= enabled.len() {
                self.highlight = 0;
            }
            let mut scroll = response.changed();
            if !enabled.is_empty() && (response.has_focus() || response.lost_focus()) {
                ui.input_mut(|input| {
                    if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                        self.highlight = (self.highlight + 1) % enabled.len();
                        scroll = true;
                    }
                    if input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                        self.highlight = (self.highlight + enabled.len() - 1) % enabled.len();
                        scroll = true;
                    }
                    if input.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                        outcome = PaletteOutcome::Action(choices[enabled[self.highlight]].3);
                    }
                });
            }
            ui.add_space(4.0);
            egui::ScrollArea::vertical()
                .max_height((screen.y - 164.0).max(108.0))
                .min_scrolled_height((screen.y - 164.0).max(108.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if choices.is_empty() {
                        theme::muted(ui, "No matching actions. Try another word.");
                    }
                    for (i, (glyph, name, shortcut, action)) in choices.into_iter().enumerate() {
                        let name = if action == RowRequest::Space && self.paths.is_empty() {
                            "Disk space"
                        } else {
                            name
                        };
                        let reason = self.disabled(action, shell);
                        let hint = if let Some(reason) = reason {
                            reason
                        } else if self.needs_scope_picker(action) {
                            "Choose scope…"
                        } else {
                            shortcut
                        };
                        let highlighted = enabled.get(self.highlight) == Some(&i);
                        let label = if theme::has_icons(ui.ctx()) {
                            format!("{glyph}   {name}")
                        } else {
                            name.to_string()
                        };
                        let button = egui::Button::selectable(highlighted, label)
                            .min_size(egui::vec2(ui.available_width(), 30.0))
                            .shortcut_text(hint);
                        let response = accessible(ui.add_enabled(reason.is_none(), button), name);
                        if scroll && highlighted {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            outcome = PaletteOutcome::Action(action);
                        }
                    }
                });
        });
        (outcome, close || popup.should_close())
    }
}

impl FFinderGuiApp {
    pub(super) fn active_scope(&self) -> Result<Vec<String>, &'static str> {
        let state = &self.state;
        let n = state.selected_count();
        if n == 0 {
            return Ok(vec![]);
        }
        if n > 1000 {
            return Err("Select at most 1,000 items");
        }
        if state.result_generation.is_none()
            || self.pending_search.is_some()
            || state.is_searching
            || state.files.as_ref().is_some_and(|files| files.preview)
        {
            return Err("Wait for current results");
        }
        let paths: Vec<_> = state
            .search_results
            .iter()
            .enumerate()
            .filter(|(index, _)| state.is_selected(*index))
            .map(|(_, row)| row.path.clone())
            .collect();
        if paths.len() != n {
            return Err("Select the files again");
        }
        Ok(paths)
    }

    pub(super) fn open_palette(&mut self, ctx: &egui::Context) {
        if self.tools_open() || self.preview.is_some() || self.recycle.is_some() {
            return;
        }
        let (paths, warning) = match self.active_scope() {
            Ok(paths) => (paths, None),
            Err(reason) => (vec![], Some(reason)),
        };
        let folder = matches!(paths.as_slice(), [path] if self.state.search_results.iter().any(|r|r.path==*path && r.kind_text=="Folder"));
        let return_to_box = ctx.memory(|m| m.has_focus(egui::Id::new("search_input")));
        self.palette = Some(Palette {
            paths,
            shelf_items: self.shelf.current_items(),
            current_query: self.state.search_text.clone(),
            warning,
            folder,
            generation: self.state.result_generation,
            query: String::new(),
            highlight: 0,
            focus: true,
            return_to_box,
            pin: false,
            scope_picker: None,
            folder_input: String::new(),
            scope_issue: None,
            query_scope_job: None,
        });
    }

    pub(super) fn tool_keys(&mut self, ctx: &egui::Context) {
        if self.state.panel != GuiPanel::Search
            || self.tools_open()
            || self.preview.is_some()
            || self.recycle.is_some()
            || self.recording_shortcut
            || egui::Popup::is_any_open(ctx)
        {
            return;
        }
        if ctx.input_mut(|i| {
            !i.modifiers.alt
                && !i.modifiers.shift
                && i.consume_key(egui::Modifiers::CTRL, egui::Key::K)
        }) {
            self.open_palette(ctx);
        } else if self.state.selected_count() > 0
            && ctx.memory(|m| m.focused().is_none())
            && ctx.input_mut(|i| {
                i.modifiers == egui::Modifiers::NONE
                    && i.consume_key(egui::Modifiers::NONE, egui::Key::F2)
            })
        {
            self.dispatch_row(ctx, RowRequest::Changes(ChangeKind::Rename));
        }
    }

    pub(super) fn drive_palette(&mut self, ctx: &egui::Context) {
        let Some(mut palette) = self.palette.take() else {
            return;
        };
        let mut collected_done = None;
        if let Some((req, _, rx)) = &palette.query_scope_job {
            match rx.try_recv() {
                Ok(Ok(paths)) => collected_done = Some(Ok((*req, paths))),
                Ok(Err(err)) => collected_done = Some(Err(err)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    collected_done = Some(Err("Query collection stopped.".into()));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(40));
                }
            }
        }
        if let Some(done) = collected_done {
            palette.query_scope_job = None;
            match done {
                Ok((req, paths)) => {
                    if let RowRequest::Changes(kind) = req {
                        self.start_changes(kind, paths.into_iter().map(|p| (p, None)).collect());
                        return;
                    }
                }
                Err(err) => {
                    palette.scope_issue = Some(err);
                }
            }
        }
        let (outcome, closed) = palette.render(ctx, self.file_actions.is_some());
        if closed && let Some((_, cancel, _)) = palette.query_scope_job.take() {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        match outcome {
            PaletteOutcome::UseShelf(request, items) => match request {
                RowRequest::Changes(kind) => self.start_changes(kind, items),
                RowRequest::Locks if items.len() == 1 => {
                    self.show_locks(items[0].0.clone(), items[0].1);
                }
                _ => {}
            },
            PaletteOutcome::UseFolder(request, folder) => {
                if request == RowRequest::Changes(ChangeKind::Copy) {
                    self.start_changes(ChangeKind::Copy, vec![(folder, None)]);
                }
            }
            PaletteOutcome::UseQuery(request) => {
                let query = palette.current_query.clone();
                let sort = self.state.sort();
                let preferred = if sort.is_none() {
                    self.state.recent.preferred()
                } else {
                    Vec::new()
                };
                let roots = self.state.folder_roots.clone();
                let volumes = self.state.volumes.clone();
                let health = self.state.status.as_ref().map(|s| s.health);
                let factory = self.client_factory.clone();
                let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
                let flag = cancel.clone();
                let (tx, rx) = std::sync::mpsc::sync_channel(1);
                let today = chrono::Local::now().date_naive();
                match std::thread::Builder::new()
                    .name("query-scope".into())
                    .spawn(move || {
                        let mut client = factory();
                        let res = collect_write_authorized_query(
                            &mut *client,
                            &query,
                            sort,
                            preferred,
                            roots,
                            &volumes,
                            health,
                            &flag,
                            today,
                        );
                        let _ = tx.send(res);
                    }) {
                    Ok(_) => palette.query_scope_job = Some((request, cancel, rx)),
                    Err(e) => palette.scope_issue = Some(e.to_string()),
                }
                self.palette = Some(palette);
                ctx.request_repaint();
                return;
            }
            PaletteOutcome::Action(request) => {
                if !matches!(
                    request,
                    RowRequest::Shelf
                        | RowRequest::Tags
                        | RowRequest::Content
                        | RowRequest::Compare
                        | RowRequest::Changes(ChangeKind::Undo | ChangeKind::Finish)
                ) && !palette.paths.is_empty()
                    && (palette.generation != self.state.result_generation
                        || self.active_scope().as_ref().ok() != Some(&palette.paths))
                {
                    self.state.last_action_issue =
                        Some("The results changed. Select the files again.".into());
                } else if request == RowRequest::Pin && !palette.pin {
                    palette.pin = true;
                    palette.focus = true;
                    self.palette = Some(palette);
                    ctx.request_repaint();
                    return;
                } else if palette.needs_scope_picker(request) && request != RowRequest::Space {
                    palette.open_scope_picker(request);
                    self.palette = Some(palette);
                    ctx.request_repaint();
                    return;
                } else if request == RowRequest::Space && palette.paths.is_empty() {
                    self.open_space(None);
                } else {
                    self.dispatch_row(ctx, request);
                }
            }
            PaletteOutcome::None if !closed => {
                self.palette = Some(palette);
                return;
            }
            PaletteOutcome::None => {}
        }
        if palette.return_to_box
            && self.state.panel == GuiPanel::Search
            && !self.tools_open()
            && self.preview.is_none()
            && self.recycle.is_none()
        {
            self.state.search_focus_requested = true;
        }
        ctx.request_repaint();
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn collect_write_authorized_query(
    client: &mut (impl GuiIpcClient + ?Sized),
    query: &str,
    sort: Option<(ffinder_query_engine::SortField, SortDirection)>,
    preferred: Vec<String>,
    roots: Vec<FolderRootStatus>,
    volumes: &[ffinder_ipc::VolumeStatus],
    service_health: Option<ServiceHealth>,
    cancel: &std::sync::atomic::AtomicBool,
    today: chrono::NaiveDate,
) -> Result<Vec<String>, String> {
    if service_health != Some(ServiceHealth::Ready) {
        return Err(
            "The indexing service is not ready. Wait until ready or select items explicitly."
                .into(),
        );
    }
    if volumes
        .iter()
        .any(|v| v.freshness != ffinder_ipc::VolumeFreshness::Fresh)
    {
        return Err(
            "An indexed volume is stale or rebuilding. Select items explicitly instead.".into(),
        );
    }
    let freeze = candidates::freeze_request(query, query, sort, preferred, None, roots, 0, today)
        .map_err(|e| e.user_message())?;
    let report = candidates::collect_candidates(client, &freeze, cancel, |_| {})
        .map_err(|e| e.user_message())?;
    if !report.can_authorize_whole_query_write() {
        if report.needs_correction_consent {
            return Err(
                "Current query suggested spelling corrections and cannot authorize bulk changes."
                    .into(),
            );
        }
        if report.uncertain_continuity {
            return Err(
                "Service continuity could not be verified. Select items explicitly instead.".into(),
            );
        }
        if report.partial {
            return Err(
                "Current query exceeded the candidate safety cap. Narrow the query or select items."
                    .into(),
            );
        }
        return Err(
            "Current query coverage is incomplete or stale. Select items explicitly instead."
                .into(),
        );
    }
    if report.rows.is_empty() {
        return Err("Current query matched no files.".into());
    }
    if report.rows.len() > 1_000 {
        return Err(format!(
            "Current query matched {} items; narrow it to at most 1,000 items.",
            report.rows.len()
        ));
    }
    Ok(report
        .rows
        .into_iter()
        .map(|r| r.path().to_owned())
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn app() -> FFinderGuiApp {
        let mut state = FFinderGuiState::new();
        state.search_text = "x".into();
        state.search_results = ["C", "B", "A"]
            .into_iter()
            .map(|name| GuiSearchResult {
                name: name.into(),
                path: format!("C:/x/{name}"),
                size_text: String::new(),
                modified_text: String::new(),
                created_text: String::new(),
                kind_text: "File".into(),
            })
            .collect();
        state.result_generation = Some(SnapshotGeneration::new(1));
        let mut app = FFinderGuiApp::with_state(
            StartupErrorClient {
                error: GuiServiceError::transport("offline"),
            },
            state,
        );
        app.last_refresh_attempt = Some(std::time::Instant::now());
        app
    }
    #[test]
    fn active_scope_follows_display_order() {
        let mut app = app();
        assert!(app.active_scope().unwrap().is_empty());
        app.state.select_result(0);
        app.state.toggle_result(2);
        let scope = app.active_scope().unwrap();
        assert_eq!(scope, ["C:/x/C", "C:/x/A"]);
        app.state.files = Some(files::Files {
            start: 100,
            total: 103,
            ..Default::default()
        });
        assert_eq!(app.active_scope().unwrap(), scope);
        app.state.files.as_mut().unwrap().preview = true;
        assert!(app.active_scope().is_err());
        app.state.files = None;
        app.state.result_generation = Some(SnapshotGeneration::new(2));
        app.state.toggle_result(2);
        assert_eq!(app.active_scope().unwrap(), ["C:/x/C"]);
        app.state.toggle_result(2);
        app.state.search_results.pop();
        assert!(app.active_scope().is_err());
        app.state.result_generation = None;
        assert!(app.active_scope().is_err());
        assert_eq!(scope, ["C:/x/C", "C:/x/A"]);
    }
    fn key(
        app: &mut FFinderGuiApp,
        ctx: &egui::Context,
        key: egui::Key,
        modifiers: egui::Modifiers,
    ) {
        let events = [true, false].map(|pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        });
        let _ = ctx.run(
            egui::RawInput {
                events: events.to_vec(),
                modifiers,
                ..Default::default()
            },
            |ctx| app.render_frame(ctx),
        );
    }
    #[test]
    fn palette_consumes_keys_once() {
        let mut app = app();
        let ctx = egui::Context::default();
        app.state.select_result(0);
        key(&mut app, &ctx, egui::Key::K, egui::Modifiers::CTRL);
        assert!(app.palette.is_some());
        key(&mut app, &ctx, egui::Key::Delete, egui::Modifiers::NONE);
        assert!(app.recycle.is_none());
        key(&mut app, &ctx, egui::Key::Escape, egui::Modifiers::NONE);
        assert!(app.palette.is_none());
        assert_eq!(app.state.search_text, "x");
        app.recycle = Some(actions::Recycle::Asking(
            vec!["x".into()],
            None,
            std::thread::spawn(|| Ok(Vec::new())),
        ));
        key(&mut app, &ctx, egui::Key::K, egui::Modifiers::CTRL);
        assert!(app.palette.is_none());
        assert!(app.recycle.is_some());
        app.recycle = None;
        app.recording_shortcut = true;
        key(&mut app, &ctx, egui::Key::K, egui::Modifiers::CTRL);
        assert!(app.palette.is_none());
    }

    struct Host;
    impl FileActions for Host {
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

    #[test]
    fn shelf_and_lock_dialogs_fit_a_narrow_window() {
        let long = format!(r"C:\{}\file.txt", "long folder name ".repeat(12));
        for scale in [1.0, 1.5, 2.0] {
            for locks in [false, true] {
                let mut app = app();
                app.file_actions = Some(std::sync::Arc::new(Host));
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
                if locks {
                    app.show_locks(long.clone(), None);
                } else {
                    app.open_shelf(vec![long.clone()]);
                }
                let mut tree = None;
                for _ in 0..4 {
                    tree = ctx
                        .run(input.clone(), |ctx| app.render_frame(ctx))
                        .platform_output
                        .accesskit_update;
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                let tree = tree.unwrap();
                let bounds = tree
                    .nodes
                    .iter()
                    .find(|(_, node)| node.label() == Some("Close") && node.bounds().is_some())
                    .expect("Close button")
                    .1
                    .bounds()
                    .unwrap();
                assert!(
                    bounds.x0 >= 0.0
                        && bounds.x1 <= 480.0
                        && bounds.y0 >= 0.0
                        && bounds.y1 <= 360.0,
                    "locks={locks}: {bounds:?} at {scale}"
                );
            }
        }
    }

    #[test]
    fn tools_and_palette_fit_a_narrow_window() {
        for scale in [1.0, 1.5, 2.0] {
            let mut app = app();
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
            let frame = |app: &mut FFinderGuiApp, input: &egui::RawInput| {
                ctx.run(input.clone(), |ctx| app.render_frame(ctx))
                    .platform_output
                    .accesskit_update
                    .unwrap()
            };
            let visible = |tree: egui::accesskit::TreeUpdate, label: &str| {
                let bounds = tree
                    .nodes
                    .iter()
                    .map(|(_, node)| node)
                    .find(|node| node.label() == Some(label) && node.bounds().is_some())
                    .unwrap()
                    .bounds()
                    .unwrap();
                assert!(
                    bounds.x0 >= 0.0
                        && bounds.x1 <= 480.0
                        && bounds.y0 >= 0.0
                        && bounds.y1 <= 360.0,
                    "{label}: {bounds:?} at {scale}"
                );
            };
            visible(frame(&mut app, &input), "Tools");
            app.open_palette(&ctx);
            let _ = frame(&mut app, &input);
            visible(frame(&mut app, &input), "Find an action");
        }
    }

    #[test]
    fn empty_selection_opens_scope_picker_without_widening() {
        for scale in [1.0, 1.5, 2.0] {
            let mut app = app();
            app.file_actions = Some(std::sync::Arc::new(Host));
            // Populate shelf with one file so shelf scope is available.
            app.open_shelf(vec![r"C:\shelf\one.txt".into()]);
            app.shelf.close_for_test();
            // No search result is selected, even though search_results has 3 items.
            assert_eq!(app.state.selected_count(), 0);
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
            app.open_palette(&ctx);
            let palette = app.palette.as_mut().unwrap();
            assert!(
                palette.paths.is_empty(),
                "must never widen to search_results"
            );
            assert!(
                palette
                    .disabled(RowRequest::Changes(ChangeKind::Copy), true)
                    .is_none()
            );
            assert!(
                palette
                    .disabled(RowRequest::Changes(ChangeKind::Rename), true)
                    .is_none()
            );
            assert!(
                palette
                    .disabled(RowRequest::Changes(ChangeKind::Move), true)
                    .is_none()
            );
            assert!(palette.disabled(RowRequest::Locks, true).is_some());
            // Enter scope picker for Copy to…
            palette.open_scope_picker(RowRequest::Changes(ChangeKind::Copy));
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
            let find = |label: &str| {
                nodes.values().find(|node| {
                    (node.label() == Some(label) || node.value() == Some(label))
                        && node.bounds().is_some()
                })
            };
            for label in [
                "Choose scope",
                "Use shelf (1 item)",
                "Folder path",
                "Continue with folder",
                "Back",
                "Cancel",
            ] {
                let bounds = find(label)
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
            // Invalid scope paths must be rejected before leaving the palette.
            let palette = app.palette.as_mut().unwrap();
            for bad in [
                r"C:\",
                r"C:\\\\",
                r"C:\Projects\..",
                r"C:\Projects\aux.txt",
                r"C:\Projects\bad<name",
                r"C:\Projects\trail ",
                r"C:\Projects\trail \sub",
                r"\\server\share\dir",
            ] {
                assert!(palette.validate_scope_folder(bad).is_err(), "{bad}");
            }
            assert!(palette.validate_scope_folder(r"C:\Projects\Demo").is_ok());
            // Without shelf or folder capability, Recycle stays disabled.
            assert!(palette.disabled(RowRequest::Recycle, true).is_some());
        }
    }

    #[test]
    fn partial_or_uncertain_current_query_cannot_authorize_write() {
        struct UntrackedClient;
        impl GuiIpcClient for UntrackedClient {
            fn send(&mut self, _: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
                Ok(IpcResponse::Search {
                    generation: SnapshotGeneration::new(1),
                    rows: vec![ffinder_query_engine::SearchResultRow::new(
                        ffinder_core_model::ItemId::new(1),
                        r"C:\d\a.txt",
                    )],
                    next_offset: None,
                    corrected: None,
                })
            }
        }
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
        let err = collect_write_authorized_query(
            &mut UntrackedClient,
            "ext:txt",
            None,
            Vec::new(),
            Vec::new(),
            &[],
            Some(ServiceHealth::Ready),
            &std::sync::atomic::AtomicBool::new(false),
            today,
        )
        .unwrap_err();
        assert!(err.contains("continuity"), "{err}");

        let stale_vol = [ffinder_ipc::VolumeStatus {
            root: r"C:\".into(),
            freshness: ffinder_ipc::VolumeFreshness::Dirty,
            dirty_reason: None,
        }];
        let err = collect_write_authorized_query(
            &mut UntrackedClient,
            "ext:txt",
            None,
            Vec::new(),
            Vec::new(),
            &stale_vol,
            Some(ServiceHealth::Ready),
            &std::sync::atomic::AtomicBool::new(false),
            today,
        )
        .unwrap_err();
        assert!(err.contains("stale"), "{err}");

        struct OverCapClient;
        impl GuiIpcClient for OverCapClient {
            fn send(&mut self, r: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
                self.send_tracked(r).map(|(resp, _)| resp)
            }
            fn send_tracked(
                &mut self,
                req: IpcRequest,
            ) -> Result<(IpcResponse, Option<ffinder_ipc::ServerIdentity>), GuiServiceError>
            {
                let IpcRequest::Search(s) = req else {
                    return Err(GuiServiceError::transport("unexpected"));
                };
                let (count, next) = match s.page.offset {
                    0 => (600, Some(600)),
                    600 => (401, None),
                    _ => panic!(),
                };
                let rows = (s.page.offset..s.page.offset + count)
                    .map(|i| {
                        ffinder_query_engine::SearchResultRow::new(
                            ffinder_core_model::ItemId::new(i as u64 + 1),
                            format!(r"C:\d\f{i:04}.txt"),
                        )
                    })
                    .collect();
                Ok((
                    IpcResponse::Search {
                        generation: SnapshotGeneration::new(1),
                        rows,
                        next_offset: next,
                        corrected: None,
                    },
                    Some(ffinder_ipc::ServerIdentity {
                        pid: 1,
                        start_time: 10,
                    }),
                ))
            }
        }
        let err = collect_write_authorized_query(
            &mut OverCapClient,
            "ext:txt",
            None,
            Vec::new(),
            Vec::new(),
            &[],
            Some(ServiceHealth::Ready),
            &std::sync::atomic::AtomicBool::new(false),
            today,
        )
        .unwrap_err();
        assert!(err.contains("1,000"), "{err}");

        // Only a location that is up to date lets a query stand for its files.
        struct TrackedClient;
        impl GuiIpcClient for TrackedClient {
            fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
                UntrackedClient.send(request)
            }
            fn send_tracked(
                &mut self,
                request: IpcRequest,
            ) -> Result<(IpcResponse, Option<ffinder_ipc::ServerIdentity>), GuiServiceError>
            {
                let server = ffinder_ipc::ServerIdentity {
                    pid: 1,
                    start_time: 10,
                };
                Ok((self.send(request)?, Some(server)))
            }
        }
        let collect = |root| {
            collect_write_authorized_query(
                &mut TrackedClient,
                "ext:txt",
                None,
                Vec::new(),
                vec![root],
                &[],
                Some(ServiceHealth::Ready),
                &std::sync::atomic::AtomicBool::new(false),
                today,
            )
        };
        assert_eq!(
            collect(FolderRootStatus::fresh("d", "C:/d")).unwrap(),
            [r"C:\d\a.txt"]
        );
        for detail in ["partial coverage", "scan queued"] {
            let err = collect(FolderRootStatus::stale("d", "C:/d", detail)).unwrap_err();
            assert!(err.contains("incomplete"), "{err}");
        }
    }
}
