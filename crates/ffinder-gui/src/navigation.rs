//! Open searches are session state. Pins and smart folders live in the existing profile.
use super::theme::{self, icon};
use super::*;

#[derive(Default)]
struct Tab {
    query: String,
    sort: Option<(GuiSortColumn, SortDirection)>,
    search_sort: Option<(GuiSortColumn, SortDirection)>,
    smart_folder_id: Option<u64>,
}
enum TabAction {
    New,
    Close,
    Select(usize),
}

#[derive(Default)]
pub(super) struct Navigation {
    tabs: Vec<Tab>,
    current: usize,
    current_smart_folder: Option<u64>,
    filters: Option<Filters>,
    saved: bool,
    name: String,
}

#[derive(Default)]
struct Filters {
    kind: &'static str,
    extensions: String,
    minimum: String,
    maximum: String,
    from: String,
    to: String,
    folder: String,
    recent: &'static str,
}

impl Filters {
    fn build(&self, base: &str) -> Result<String, &'static str> {
        let mut terms = vec![base.trim().to_owned()];
        if !self.kind.is_empty() {
            terms.push(format!("type:{}", self.kind));
        }
        if !self.folder.trim().is_empty() {
            if self.folder.contains(['"', '\r', '\n']) {
                return Err("Enter a folder without quotes.");
            }
            terms.push(format!("within:\"{}\"", self.folder.trim()));
        }
        if !self.extensions.trim().is_empty() {
            let extensions: Vec<_> = self
                .extensions
                .split(',')
                .map(|x| x.trim().trim_start_matches('.'))
                .collect();
            if extensions.iter().any(|e| {
                e.is_empty()
                    || e.contains(|c: char| {
                        c.is_whitespace() || matches!(c, ':' | '"' | '/' | '\\')
                    })
            }) {
                return Err("Separate extensions with commas, for example pdf, docx.");
            }
            terms.push(format!("ext:{}", extensions.join(",")));
        }
        let mut low = 0;
        for (value, op) in [(&self.minimum, ">="), (&self.maximum, "<=")] {
            if !value.trim().is_empty() {
                let size = value
                    .trim()
                    .parse::<u64>()
                    .ok()
                    .and_then(|v| v.checked_mul(1_000_000))
                    .ok_or("Enter sizes in whole megabytes.")?;
                if size < low {
                    return Err("Maximum size is smaller than minimum size.");
                }
                low = size;
                terms.push(format!("size:{op}{size}"));
            }
        }
        if !self.recent.is_empty() {
            terms.push(format!("modified:{}", self.recent));
        } else {
            for (day, op) in [(&self.from, ">="), (&self.to, "<=")] {
                let day = day.trim();
                if day.is_empty() {
                    continue;
                }
                if day.len() != 10 || !day.bytes().all(|c| c.is_ascii_digit() || c == b'-') {
                    return Err("Use dates like 2026-03-01.");
                }
                terms.push(format!("modified:{op}{day}"));
            }
            if !self.to.trim().is_empty() && self.from.trim() > self.to.trim() {
                return Err("End date is earlier than start date.");
            }
        }
        let query = terms.join(" ").trim().to_owned();
        if query == base.trim() {
            return Err("Choose at least one filter.");
        }
        match ffinder_query_engine::split_client_query(&query) {
            ffinder_query_engine::ClientQuerySplit::Ordinary => {
                ffinder_query_engine::parse_query(&query)
                    .map_err(|_| "Check the dates and search terms.")?;
            }
            ffinder_query_engine::ClientQuerySplit::Local(_) => {}
            ffinder_query_engine::ClientQuerySplit::Incomplete(_)
            | ffinder_query_engine::ClientQuerySplit::Diagnostic(_) => {
                return Err("Check the dates and search terms.");
            }
        }
        Ok(query)
    }

    fn edit(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::strong("File type"));
        ui.horizontal_wrapped(|ui| {
            for (name, value) in [
                ("Any", ""),
                ("Files", "file"),
                ("Folders", "folder"),
                ("Documents", "document"),
                ("Pictures", "picture"),
                ("Videos", "video"),
                ("Audio", "audio"),
                ("Archives", "archive"),
                ("Apps", "app"),
                ("Code", "code"),
            ] {
                if ui.selectable_label(self.kind == value, name).clicked() {
                    self.kind = value;
                }
            }
        });
        let field = |ui: &mut egui::Ui, value: &mut String, hint: &str, label: &str, width: f32| {
            accessible(
                ui.add(
                    egui::TextEdit::singleline(value)
                        .hint_text(hint)
                        .desired_width(width),
                ),
                label,
            );
        };
        ui.label(theme::strong("Extensions"));
        field(
            ui,
            &mut self.extensions,
            "pdf, docx",
            "Extensions",
            ui.available_width(),
        );
        ui.label(theme::strong("Folder and subfolders"));
        field(
            ui,
            &mut self.folder,
            r"C:\Projects",
            "Folder and subfolders",
            ui.available_width(),
        );
        ui.label(theme::strong("Size in MB"));
        ui.horizontal(|ui| {
            let width = ui.available_width() * 0.43;
            field(ui, &mut self.minimum, "Minimum", "Minimum size", width);
            field(ui, &mut self.maximum, "Maximum", "Maximum size", width);
        });
        ui.label(theme::strong("Modified"));
        ui.horizontal_wrapped(|ui| {
            for (name, value) in [
                ("Dates", ""),
                ("Today", "today"),
                ("Last 7 days", "week"),
                ("Last 30 days", "month"),
            ] {
                if ui.selectable_label(self.recent == value, name).clicked() {
                    self.recent = value;
                }
            }
        });
        if self.recent.is_empty() {
            ui.horizontal(|ui| {
                let width = ui.available_width() * 0.43;
                field(
                    ui,
                    &mut self.from,
                    "From YYYY-MM-DD",
                    "Modified from",
                    width,
                );
                field(ui, &mut self.to, "To YYYY-MM-DD", "Modified through", width);
            });
        }
    }
}

impl FFinderGuiApp {
    fn change_tab(&mut self, action: TabAction) {
        let nav = &mut self.navigation;
        if nav.tabs.is_empty() {
            nav.tabs.push(Tab::default());
        }
        nav.tabs[nav.current] = Tab {
            query: std::mem::take(&mut self.state.search_text),
            sort: self.state.sort,
            search_sort: self.state.search_sort,
            smart_folder_id: nav.current_smart_folder.take(),
        };
        match action {
            TabAction::New => {
                nav.current = nav.tabs.len();
                nav.tabs.push(Tab::default());
            }
            TabAction::Close => {
                nav.tabs.remove(nav.current);
                if nav.tabs.is_empty() {
                    nav.tabs.push(Tab::default());
                }
                nav.current = nav.current.min(nav.tabs.len() - 1);
            }
            TabAction::Select(index) => nav.current = index,
        }
        let next = std::mem::take(&mut nav.tabs[nav.current]);
        self.cancel_active_search();
        self.state.clear_results();
        self.state.search_issue = None;
        self.previous_rows.clear();
        self.select_first = false;
        self.resort = false;
        self.state.search_text = next.query;
        self.state.sort = next.sort;
        self.state.search_sort = next.search_sort;
        self.navigation.current_smart_folder = next.smart_folder_id;
        if let Some(sf_id) = next.smart_folder_id {
            match self.render_saved_tag_folder(sf_id) {
                Ok(rendered) => self.state.search_text = rendered,
                Err(msg) => {
                    self.state.search_issue = Some(GuiSearchIssue::InvalidQuery { message: msg });
                    return;
                }
            }
        }
        self.state.search_focus_requested = true;
        self.select_query = true;
        if self.state.has_query() {
            self.pending_search = Some((0.0, 0));
        }
    }

    pub(super) fn show_tabs(&mut self, ui: &mut egui::Ui) {
        let count = self.navigation.tabs.len();
        if !self.tools_open() && self.recycle.is_none() && self.preview.is_none() {
            use egui::{Key, Modifiers};
            let command = ui.input_mut(|input| {
                if input.consume_key(Modifiers::CTRL, Key::T) {
                    Some(TabAction::New)
                } else if count > 1 && input.consume_key(Modifiers::CTRL, Key::W) {
                    Some(TabAction::Close)
                } else if count > 1 && input.consume_key(Modifiers::CTRL, Key::Tab) {
                    Some(TabAction::Select((self.navigation.current + 1) % count))
                } else {
                    None
                }
            });
            if let Some(command) = command {
                self.change_tab(command);
            }
        }
        if self.navigation.tabs.len() < 2 {
            return;
        }
        let mut command = None;
        ui.horizontal(|ui| {
            if theme::show_icon_button(ui, icon::CLEAR, "Close current tab").clicked() {
                command = Some(TabAction::Close);
            }
            egui::ScrollArea::horizontal()
                .id_salt("open_tabs")
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (n, tab) in self.navigation.tabs.iter().enumerate() {
                            let current = n == self.navigation.current;
                            let query = if current {
                                &self.state.search_text
                            } else {
                                &tab.query
                            };
                            let label = if query.trim().is_empty() {
                                "All files"
                            } else {
                                query.trim()
                            };
                            let mut title: String = label.chars().take(24).collect();
                            if title.len() < label.len() {
                                title.push('…');
                            }
                            let button = ui.selectable_label(current, title).on_hover_text(label);
                            if !current && button.clicked() {
                                command = Some(TabAction::Select(n));
                            }
                            if current && self.select_query {
                                button.scroll_to_me(None);
                            }
                        }
                    });
                });
        });
        if let Some(action) = command {
            self.change_tab(action);
        }
    }

    pub(super) fn search_tools(&mut self, ui: &mut egui::Ui) {
        if theme::show_icon_button(ui, "\u{E710}", "New tab").clicked() {
            self.change_tab(TabAction::New);
        }
        if theme::show_icon_button(ui, "\u{E734}", "Saved").clicked() {
            self.navigation.saved = true;
        }
        if theme::show_icon_button(ui, "\u{E71C}", "Filters").clicked() {
            self.navigation.filters = Some(Filters::default());
        }
    }

    pub(super) fn set_active_smart_folder(&mut self, id: Option<u64>) {
        self.navigation.current_smart_folder = id;
    }

    /// Transfers a query from the compact launcher to an existing identical tab
    /// or opens a new tab without overwriting unrelated open tabs.
    pub(super) fn open_query_in_tab(&mut self, query: String) {
        let trimmed = query.trim();
        if trimmed.is_empty() || self.state.search_text.trim() == trimmed {
            return;
        }
        if let Some(index) = self
            .navigation
            .tabs
            .iter()
            .enumerate()
            .position(|(n, tab)| n != self.navigation.current && tab.query.trim() == trimmed)
        {
            self.change_tab(TabAction::Select(index));
            return;
        }
        self.change_tab(TabAction::New);
        self.state.set_search_text(query);
        self.submit_search_explicit(0);
    }

    #[cfg(test)]
    pub(super) fn active_smart_folder(&self) -> Option<u64> {
        self.navigation.current_smart_folder
    }

    pub(super) fn tools_open(&self) -> bool {
        self.navigation.filters.is_some()
            || self.navigation.saved
            || self.palette.is_some()
            || self.shelf.is_open()
            || self.changes.is_open()
            || self.locks.is_some()
            || self.tags.is_open()
            || self.content.is_open()
            || self.compare.is_open()
            || self.cleanup.is_open()
            || self.similar.is_open()
            || self.archives.is_open()
            || self.conversion.is_open()
            || self.launcher.is_open()
    }

    pub(super) fn toggle_pin(&mut self, path: &str) {
        let Some(mut profile) = self.state.profile_for_write() else {
            return;
        };
        let path = windows_path(path);
        if profile
            .bookmarks()
            .iter()
            .any(|b| windows_path(b.path()) == path)
        {
            let names = profile
                .bookmarks()
                .iter()
                .filter(|b| windows_path(b.path()) == path)
                .map(|b| b.name().to_owned())
                .collect::<Vec<_>>();
            for name in names {
                profile.remove_bookmark(&name);
            }
        } else {
            let stem = display_name_from_path(&path);
            let mut label = stem.clone();
            for number in 2.. {
                if !profile.bookmarks().iter().any(|b| b.name() == label) {
                    break;
                }
                label = format!("{stem} ({number})");
            }
            profile.add_bookmark(Bookmark::new(label, path));
        }
        self.state.write_and_apply_profile(&profile);
    }

    fn remove_smart_folder(&mut self, name: &str) {
        if let Some(mut profile) = self.state.profile_for_write() {
            profile.remove_saved_filter(name);
            self.state.write_and_apply_profile(&profile);
        }
    }

    pub(super) fn render_tools(&mut self, ctx: &egui::Context) {
        if self.navigation.filters.is_none() && !self.navigation.saved {
            return;
        }
        let mut close = false;
        let mut query = None;
        let size = ctx.screen_rect().size();
        let popup = egui::Modal::new(egui::Id::new("search_tools")).show(ctx, |ui| {
            ui.set_width((size.x - 70.0).clamp(280.0, 480.0));
            ui.horizontal(|ui| {
                ui.heading(if self.navigation.saved {
                    "Saved"
                } else {
                    "Add filters"
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = theme::show_icon_button(ui, icon::CLEAR, "Close").clicked();
                });
            });
            egui::ScrollArea::vertical()
                .max_height((size.y - 135.0).max(190.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    if let Some(filters) = &mut self.navigation.filters {
                        filters.edit(ui);
                        ui.separator();
                        match filters.build(&self.state.search_text) {
                            Ok(search) => {
                                theme::muted(ui, &search);
                                if ui.add(theme::primary_button(ui, "Apply filters")).clicked() {
                                    query = Some(search);
                                }
                            }
                            Err(message) => {
                                theme::muted(ui, message);
                            }
                        }
                    } else {
                        ui.label(theme::strong("Smart folders"));
                        theme::muted(ui, "Save a search to run it again with the latest files.");
                        if self.state.has_query() {
                            ui.horizontal(|ui| {
                                let name = &mut self.navigation.name;
                                accessible(
                                    ui.add(
                                        egui::TextEdit::singleline(name)
                                            .hint_text("Name this search")
                                            .desired_width(
                                                (ui.available_width() - 100.0).max(120.0),
                                            ),
                                    ),
                                    "Smart folder name",
                                );
                                let updating = self
                                    .state
                                    .saved_filters
                                    .iter()
                                    .any(|f| f.name == name.trim());
                                if ui
                                    .add_enabled(
                                        !name.trim().is_empty(),
                                        egui::Button::new(if updating { "Update" } else { "Save" }),
                                    )
                                    .clicked()
                                {
                                    self.state
                                        .save_current_search_filter(name.trim().to_owned());
                                    if self.state.profile_issue.is_none() {
                                        name.clear();
                                    }
                                }
                            });
                        }
                        for filter in self.state.saved_filters.clone() {
                            ui.horizontal(|ui| {
                                if accessible(
                                    ui.button("Remove"),
                                    &format!("Remove smart folder {}", filter.name),
                                )
                                .clicked()
                                {
                                    self.remove_smart_folder(&filter.name);
                                }
                                if ui
                                    .add(egui::Button::new(&filter.name).truncate())
                                    .on_hover_text(&filter.query)
                                    .clicked()
                                {
                                    query = Some(filter.query);
                                }
                            });
                        }
                        ui.separator();
                        ui.label(theme::strong("Pinned files and folders"));
                        theme::muted(ui, "Right-click a search result to pin it here.");
                        if let Some(path) = self.state.selected_result_path().map(str::to_owned)
                            && !self
                                .state
                                .bookmarks
                                .iter()
                                .any(|b| windows_path(&b.path) == windows_path(&path))
                            && ui.button("Pin selected result").clicked()
                        {
                            self.toggle_pin(&path);
                        }
                        for pin in self.state.bookmarks.clone() {
                            ui.horizontal(|ui| {
                                if accessible(ui.button("Unpin"), &format!("Unpin {}", pin.name))
                                    .clicked()
                                {
                                    self.toggle_pin(&pin.path);
                                }
                                if ui
                                    .add(egui::Button::new(&pin.name).truncate())
                                    .on_hover_text(&pin.path)
                                    .clicked()
                                {
                                    match platform_open_file(&windows_path(&pin.path)) {
                                        Ok(()) => {
                                            self.state.remember_opened(&[pin.path]);
                                            close = true;
                                        }
                                        Err(message) => {
                                            self.state.last_action_issue = Some(message);
                                            close = true;
                                        }
                                    }
                                }
                            });
                        }
                        if let Some(issue) = &self.state.profile_issue {
                            ui.colored_label(ui.visuals().error_fg_color, &issue.message);
                        }
                    }
                });
        });
        if close || popup.should_close() || query.is_some() {
            self.navigation.saved = false;
            self.navigation.filters = None;
            self.state.search_focus_requested = true;
        }
        if let Some(query) = query {
            self.replace_query(ctx, query);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{GuiServiceError, StartupErrorClient};

    fn app() -> FFinderGuiApp {
        FFinderGuiApp::with_state(
            StartupErrorClient {
                error: GuiServiceError::transport("offline"),
            },
            FFinderGuiState::new(),
        )
    }

    #[test]
    fn closing_a_tab_restores_the_original_query_and_sort_without_stale_results() {
        let mut app = app();
        app.state.search_text = "cats".into();
        app.state.search_sort = Some((GuiSortColumn::Size, SortDirection::Descending));
        app.state.mark_search_in_progress_for_test("first");
        app.change_tab(TabAction::New);
        assert!(app.state.search_text.is_empty());
        assert!(app.state.active_cancellation_id.is_none());
        app.state.search_text = "dogs".into();
        app.change_tab(TabAction::Select(0));
        assert_eq!(app.state.search_text, "cats");
        assert_eq!(
            app.state.search_sort,
            Some((GuiSortColumn::Size, SortDirection::Descending))
        );
        app.change_tab(TabAction::Close);
        assert_eq!(app.state.search_text, "dogs");
        assert_eq!(app.navigation.tabs.len(), 1);
    }

    #[test]
    fn visual_filters_preserve_quoted_words_and_reject_injected_terms() {
        let mut filters = Filters {
            folder: r"C:\Work stuff".into(),
            extensions: "pdf, docx".into(),
            minimum: "2".into(),
            maximum: "8".into(),
            from: "2026-03-01".into(),
            to: "2026-07-12".into(),
            ..Default::default()
        };
        let query = filters.build(r#""green folder" -draft"#).unwrap();
        assert!(query.contains(r#""green folder" -draft"#));
        assert!(query.contains("ext:pdf,docx"));
        assert!(query.contains(r#"within:"C:\Work stuff""#));
        assert!(ffinder_query_engine::parse_query(&query).is_ok());
        filters.extensions = "pdf type:folder".into();
        assert!(filters.build("").is_err());
        filters.extensions.clear();
        filters.folder.push('"');
        assert!(filters.build("").is_err());
        filters.folder.clear();
        filters.minimum = "15".into();
        assert!(filters.build("").is_err());
    }

    #[test]
    fn pins_and_smart_folders_survive_opening_files_and_can_be_removed() {
        let mut app = app();
        let dir = tempfile::tempdir().unwrap();
        app.state
            .set_profile_path(dir.path().join("prefs").to_string_lossy());
        app.state.search_text = "modified:week".into();
        app.state.save_current_search_filter("Last week");
        app.toggle_pin(r"C:\work\log.txt");
        app.toggle_pin(r"D:\backup\log.txt");
        app.state.remember_opened(&[r"C:\file".into()]);
        app.state.load_profile();
        assert_eq!(app.state.bookmarks.len(), 2);
        assert_eq!(app.state.saved_filters[0].query, "modified:week");
        app.toggle_pin(r"C:\work\log.txt");
        app.remove_smart_folder("Last week");
        app.state.load_profile();
        assert_eq!(app.state.bookmarks[0].path, r"D:\backup\log.txt");
        assert!(app.state.saved_filters.is_empty());
    }

    #[test]
    fn tagged_smart_folder_retains_id_across_tab_switch() {
        let mut app = app();
        let cat = ffinder_user_profile::tags::TagCatalog::default();
        let create = cat.edit(ffinder_user_profile::tags::TagAction::CreateTag {
            name: "Work".into(),
            color: None,
        });
        let cat = cat.apply(create, 1).unwrap();
        let tid = cat.tags[0].id;
        let save = cat.edit(ffinder_user_profile::tags::TagAction::SaveSmartFolder {
            name: "Work PDFs".into(),
            segments: vec![
                ffinder_user_profile::tags::SmartSegment::TagId(tid),
                ffinder_user_profile::tags::SmartSegment::Metadata("ext:pdf".into()),
            ],
        });
        let cat = cat.apply(save, 1).unwrap();
        let sf_id = cat.smart_folders[0].id;
        app.set_tag_catalog_for_test(cat.clone());
        app.set_active_smart_folder(Some(sf_id));
        app.state.search_text = "tag:Work ext:pdf".into();
        app.change_tab(TabAction::New);
        assert_eq!(app.active_smart_folder(), None);
        // Rename the underlying tag while on another tab.
        let rename = cat.edit(ffinder_user_profile::tags::TagAction::RenameTag {
            tag_id: tid,
            name: "Client Work".into(),
        });
        let renamed = cat.apply(rename, 1).unwrap();
        app.set_tag_catalog_for_test(renamed.clone());
        app.change_tab(TabAction::Select(0));
        assert_eq!(app.active_smart_folder(), Some(sf_id));
        assert_eq!(app.state.search_text, r#"tag:"Client Work" ext:pdf"#);
        // Delete tag and switch away + back: evaluation is blocked.
        let del = renamed.edit(ffinder_user_profile::tags::TagAction::DeleteTag { tag_id: tid });
        let deleted = renamed.apply(del, 1).unwrap();
        app.set_tag_catalog_for_test(deleted);
        app.change_tab(TabAction::Select(1));
        app.change_tab(TabAction::Select(0));
        assert!(matches!(
            app.state.search_issue,
            Some(GuiSearchIssue::InvalidQuery { .. })
        ));
    }
}
