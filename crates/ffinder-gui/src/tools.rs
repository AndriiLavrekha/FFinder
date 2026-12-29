//! The palette borrows the result menu's commands and freezes its selection.
use super::search_view::{ROW_ACTIONS, RowRequest};
use super::theme::{self, icon};
use super::*;

pub(super) struct Palette {
    paths: Vec<String>,
    warning: Option<&'static str>,
    generation: Option<SnapshotGeneration>,
    folder: bool,
    query: String,
    highlight: usize,
    focus: bool,
    return_to_box: bool,
    pin: bool,
}

impl Palette {
    fn disabled(&self, action: RowRequest, shell: bool) -> Option<&'static str> {
        use RowRequest::*;
        let n = self.paths.len();
        if matches!(
            action,
            Shelf | Changes(ChangeKind::Undo | ChangeKind::Finish)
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
            return Some("Select a result first");
        }
        match action {
            Copy | Recycle | AddToShelf | Changes(_) | Locks if !shell => {
                Some("Needs Windows file actions")
            }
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

    fn render(&mut self, ctx: &egui::Context, shell: bool) -> (Option<RowRequest>, bool) {
        let mut chosen = None;
        let mut close = false;
        let screen = ctx.screen_rect().size();
        let popup = egui::Modal::new(egui::Id::new("tools_palette")).show(ctx, |ui| {
            ui.set_width((screen.x - 68.0).clamp(240.0, 480.0));
            ui.horizontal(|ui| {
                ui.heading("Tools");
                let title = match self.paths.as_slice() {
                    [] => self.warning.unwrap_or("No selection").to_owned(),
                    [path] => display_name_from_path(path),
                    many => format!("{} selected", many.len()),
                };
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = theme::show_icon_button(ui, icon::CLEAR, "Close tools").clicked();
                    ui.add(egui::Label::new(egui::RichText::new(title).weak()).truncate());
                });
            });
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
                        chosen = Some(RowRequest::Pin);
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
                        chosen = Some(choices[enabled[self.highlight]].3);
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
                        let highlighted = enabled.get(self.highlight) == Some(&i);
                        let label = if theme::has_icons(ui.ctx()) {
                            format!("{glyph}   {name}")
                        } else {
                            name.to_string()
                        };
                        let button = egui::Button::selectable(highlighted, label)
                            .min_size(egui::vec2(ui.available_width(), 30.0))
                            .shortcut_text(reason.unwrap_or(shortcut));
                        let response = accessible(ui.add_enabled(reason.is_none(), button), name);
                        if scroll && highlighted {
                            response.scroll_to_me(None);
                        }
                        if response.clicked() {
                            chosen = Some(action);
                        }
                    }
                });
        });
        (chosen, close || popup.should_close())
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
            warning,
            folder,
            generation: self.state.result_generation,
            query: String::new(),
            highlight: 0,
            focus: true,
            return_to_box,
            pin: false,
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
        let (request, closed) = palette.render(ctx, self.file_actions.is_some());
        if let Some(request) = request {
            if !matches!(
                request,
                RowRequest::Shelf | RowRequest::Changes(ChangeKind::Undo | ChangeKind::Finish)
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
            } else if request == RowRequest::Space && palette.paths.is_empty() {
                self.open_space(None);
            } else {
                self.dispatch_row(ctx, request);
            }
        } else if !closed {
            self.palette = Some(palette);
            return;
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
}
