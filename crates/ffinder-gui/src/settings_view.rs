//! Settings and index status, and the messages above every screen.
use super::theme::{self, icon};
use super::*;
use egui::{Align, Layout, RichText};

const PAGE_WIDTH: f32 = 760.0;

const SCAN_COMPLETE: &str = "Scan complete. New changes may take a moment to appear.";

/// Scan details in plain words.
fn detail_text(part: &str) -> &str {
    match part {
        "reconciliation completed; stale until watcher baseline is active"
        | "recursive scan completed; stale until reconciliation" => SCAN_COMPLETE,
        "configured; scan required" => "Waiting for the first scan.",
        "scanning" => "Scanning now.",
        "scan queued" => "Waiting to be scanned.",
        other => other,
    }
}

/// What the window calls the state of a location.
fn freshness_text(root: &FolderRootStatus) -> &'static str {
    let detail = root.detail.as_deref().unwrap_or_default();
    let working = |part| matches!(part, "scanning" | "scan queued");
    match root.freshness {
        FolderRootFreshness::Offline => "Offline",
        FolderRootFreshness::Fresh => "Up to date",
        FolderRootFreshness::Stale
            if detail.starts_with("partial coverage") && !detail.split(" | ").any(working) =>
        {
            "Partly indexed"
        }
        FolderRootFreshness::Stale => "Checking for changes",
    }
}

fn is_drive(path: &str) -> bool {
    path.trim_end_matches(['/', '\\']).ends_with(':')
}

/// Icon and path of a location, with room for buttons on the right.
fn location_row(ui: &mut egui::Ui, path: &str, add_buttons: impl FnOnce(&mut egui::Ui)) {
    let colors = theme::palette(ui);
    ui.horizontal(|ui| {
        let (glyph, color) = if is_drive(path) {
            (icon::DRIVE, colors.accent)
        } else {
            (icon::FOLDER, colors.folder)
        };
        theme::paint_icon(ui, glyph, 18.0, color);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            add_buttons(ui);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                let text = theme::strong(windows_path(path));
                ui.add(egui::Label::new(text).truncate());
            });
        });
    });
}

impl FFinderGuiApp {
    /// Settings or index status, with the way back to the search.
    pub(super) fn render_page(&mut self, ctx: &egui::Context, panel: GuiPanel) {
        self.record_shortcut(ctx);
        let fill = egui::Frame::new().fill(ctx.style().visuals.panel_fill);
        egui::TopBottomPanel::top("page_header")
            .frame(fill.inner_margin(egui::Margin::symmetric(16, 10)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let back = theme::show_icon_button(ui, icon::BACK, "Back to search");
                    // Escape in a text field only leaves the field.
                    let escape = ui.memory(|memory| memory.focused().is_none())
                        && ui.input(|input| input.key_pressed(egui::Key::Escape));
                    if back.clicked() || escape {
                        self.open_panel(GuiPanel::Search);
                    }
                    for (page, label) in [
                        (GuiPanel::Settings, "Settings"),
                        (GuiPanel::Diagnostics, "Index status"),
                    ] {
                        let text = theme::strong(label).size(16.0);
                        if ui.selectable_label(panel == page, text).clicked() && panel != page {
                            self.open_panel(page);
                        }
                    }
                });
            });
        egui::CentralPanel::default()
            .frame(fill.inner_margin(egui::Margin::symmetric(16, 0)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(("panel", panel as u8))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = ui.available_width().min(PAGE_WIDTH);
                        let side = (ui.available_width() - width) / 2.0;
                        ui.horizontal_top(|ui| {
                            ui.add_space(side);
                            ui.vertical(|ui| {
                                ui.set_width(width);
                                ui.add_space(12.0);
                                self.render_notices(ui);
                                if panel == GuiPanel::Settings {
                                    self.render_settings(ui);
                                } else {
                                    self.render_index_status(ui);
                                }
                                ui.add_space(12.0);
                            });
                        });
                    });
            });
    }

    pub(super) fn open_panel(&mut self, panel: GuiPanel) {
        self.recording_shortcut = false;
        self.activity = activity::ActivityView::default();
        if panel == GuiPanel::Settings
            && let Some(startup) = &mut self.startup
        {
            startup.refresh();
        }
        if panel == GuiPanel::Settings
            && let Some(explorer) = &mut self.explorer
        {
            explorer.refresh();
        }
        self.state.set_panel(panel);
        if panel == GuiPanel::Search {
            self.state.on_hud_shown();
        } else {
            self.refresh_status();
        }
    }

    /// At most a few short messages: connection, privacy, updates.
    pub(super) fn render_notices(&mut self, ui: &mut egui::Ui) {
        self.show_recovery_notice(ui);
        self.render_pause_notice(ui);
        if let Some(banner) = self.state.connection_banner() {
            let color = ui.visuals().warn_fg_color;
            theme::callout(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    theme::status(ui, color, &banner);
                    if ui.button("Refresh").clicked() {
                        self.refresh_status();
                    }
                });
                if let Some(action) = self.state.connection_next_action() {
                    theme::muted(ui, action);
                }
            });
        }
        if self.state.should_show_metadata_warning() {
            theme::callout(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(theme::strong("Search privacy"));
                    if ui.button("Got it").clicked() {
                        self.state.accept_metadata_warning();
                    }
                });
                theme::muted(ui, METADATA_PRIVACY_WARNING);
            });
        } else {
            self.updates.render_notice(ui);
        }
    }

    fn render_settings(&mut self, ui: &mut egui::Ui) {
        let ready = self.state.actions_enabled() && !self.control_pending;
        if self.setup.is_some() {
            self.render_setup(ui, ready);
            return;
        }
        theme::card(ui, "Drives and folders", |ui| {
            self.render_locations(ui, ready)
        });
        if let Some(startup) = &mut self.startup {
            theme::card(ui, "Startup at Windows sign-in", |ui| {
                startup.render(ui, |ui, mode| {
                    ui.horizontal_wrapped(|ui| {
                        ui.radio_value(mode, StartupMode::Off, "Off");
                        ui.radio_value(mode, StartupMode::Window, "Open the search window");
                        ui.radio_value(mode, StartupMode::Background, "Run in the background");
                    });
                })
            });
        }
        if let Some(explorer) = &mut self.explorer {
            theme::card(ui, "File Explorer", |ui| {
                explorer.render(ui, |ui, enabled| {
                    ui.checkbox(
                        enabled,
                        "Show “Search with FFinder” when I right-click a folder",
                    );
                });
                theme::muted(
                    ui,
                    "Searches indexed files only. On Windows 11, choose Show more options.",
                );
            });
        }
        if self.shortcut_support != shortcut::Support::None {
            theme::card(ui, "Keyboard shortcut", |ui| self.render_shortcut(ui));
        }
        if self.file_actions.is_some() {
            theme::card(ui, "Conversion and external providers", |ui| {
                theme::muted(
                    ui,
                    "Built-in still-image conversions (PNG, JPEG, WebP) and image-to-PDF run in the isolated Low-IL worker. Optional external providers (FFmpeg, ImageMagick, WinMerge, 7-Zip) are disabled and hidden until installed, explicitly approved, and able to satisfy full confinement.",
                );
            });
        }
        theme::card(ui, "Result columns", |ui| {
            theme::muted(
                ui,
                "Drag the edge of a column in the results to change its width.",
            );
            ui.horizontal_wrapped(|ui| self.render_column_choices(ui));
        });
        theme::card(ui, "Opened files", |ui| self.render_recent(ui));
        theme::card(ui, "File changes", |ui| self.render_file_changes(ui));
        if let Some(trends) = &mut self.trends {
            theme::card(ui, "Folder sizes", |ui| trends.settings(ui));
        }
        theme::card(ui, "Saved searches", |ui| self.render_saved_searches(ui));
        theme::card(ui, "Updates", |ui| self.updates.render_settings(ui));
        theme::card(ui, "Faster start", |ui| self.render_cache(ui, ready));
        ui.collapsing("Advanced", |ui| self.render_profile(ui));
    }

    fn render_setup(&mut self, ui: &mut egui::Ui, ready: bool) {
        let mut request = None;
        let mut back = false;
        let pending = self.control_pending;
        if let Some(setup) = &mut self.setup {
            ui.add_enabled_ui(!pending, |ui| {
                request = setup.render(ui, ready);
                back = ui.button("Back to settings").clicked();
            });
        }
        if let Some(request) = request {
            self.submit_control(request);
        }
        if back {
            self.setup = None;
        }
    }

    fn render_locations(&mut self, ui: &mut egui::Ui, ready: bool) {
        self.render_pause_buttons(ui, ready);
        theme::muted(
            ui,
            "FFinder searches the names in these places. Removing one never deletes files.",
        );
        let mut request = None;
        for root in &self.state.folder_roots {
            ui.separator();
            location_row(ui, &root.path, |ui| {
                let remove = ui
                    .add_enabled(
                        ready && !self.index_controls.editing(),
                        egui::Button::new("Remove"),
                    )
                    .on_hover_text("Stop searching here. Your files stay.");
                if accessible(remove, &format!("Remove {}", root.path)).clicked() {
                    request = Some(IpcRequest::FolderRootRemove {
                        id: root.id.clone(),
                    });
                }
                let rescan = ui
                    .add_enabled(
                        ready && !self.index_controls.paused(),
                        egui::Button::new("Rescan"),
                    )
                    .on_hover_text("Read this place again from the start.");
                if accessible(rescan, &format!("Rescan {}", root.path)).clicked() {
                    request = Some(IpcRequest::FolderRootRebuild {
                        id: root.id.clone(),
                        force: true,
                    });
                }
                let edit = ui.add_enabled(
                    ready && !self.index_controls.editing(),
                    egui::Button::new("Exclusions"),
                );
                if accessible(edit, &format!("Edit exclusions for {}", root.path)).clicked() {
                    request = Some(IpcRequest::FolderExclusions {
                        id: root.id.clone(),
                        exclusions: None,
                    });
                }
                if root.freshness == FolderRootFreshness::Offline {
                    ui.colored_label(ui.visuals().warn_fg_color, "Offline");
                }
            });
            if let Some(edit) = self.index_controls.editor(ui, &root.id, ready) {
                request = Some(edit);
            }
        }
        self.index_controls.show_notice(ui);
        if let Some(request) = request {
            self.submit_control(request);
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let add = theme::primary_button(ui, "Add drives or folders");
            if ui.add_enabled(ready, add).clicked() {
                self.setup = Some(setup::Setup::new(self.state.folder_roots.is_empty()));
            }
            self.render_reindex_button(ui, ready && !self.index_controls.paused());
        });
        self.render_reindex_progress(ui);
        if self.reindex.is_some() {
        } else if self.control_pending {
            theme::muted(ui, "Working…");
        } else if !ready {
            theme::muted(ui, "Available again when FFinder is connected.");
        }
        if let Some(issue) = self.state.folder_root_issue() {
            ui.colored_label(ui.visuals().error_fg_color, issue);
        }
    }

    fn render_cache(&mut self, ui: &mut egui::Ui, ready: bool) {
        theme::muted(
            ui,
            "FFinder can save names, folders, sizes and dates, so that it is ready seconds after a start. The saved files are not encrypted. File contents are never saved.",
        );
        ui.horizontal_wrapped(|ui| {
            let mut buttons = Vec::new();
            match self.cache_enabled {
                Some(true) => {
                    theme::status(ui, theme::palette(ui).good, "On");
                    buttons.push(("Disable and clear", CacheAction::Disable));
                    buttons.push(("Clear saved files", CacheAction::Clear));
                }
                Some(false) => {
                    theme::status(ui, theme::palette(ui).muted, "Off");
                    buttons.push(("Turn on", CacheAction::Enable));
                }
                None => buttons.push(("Check status", CacheAction::Status)),
            }
            for (label, action) in buttons {
                if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
                    self.submit_control(IpcRequest::Cache(action));
                }
            }
        });
        if let Some(directory) = &self.cache_directory {
            let text = RichText::new(directory).small().weak();
            ui.add(egui::Label::new(text).wrap().selectable(true));
        }
        if let Some(notice) = &self.cache_notice {
            ui.label(notice);
        }
    }

    fn render_saved_searches(&mut self, ui: &mut egui::Ui) {
        for filter in self.state.saved_filters.clone() {
            ui.horizontal_wrapped(|ui| {
                let label = format!("Search {}", filter.name);
                if accessible(ui.button("Search"), &label).clicked() {
                    self.state.set_search_text(filter.query.clone());
                    self.open_panel(GuiPanel::Search);
                    self.submit_search(0);
                }
                ui.label(theme::strong(filter.name));
                ui.label(RichText::new(filter.query).weak());
            });
        }
        let query = self.state.search_text.trim().to_owned();
        if query.is_empty() {
            theme::muted(
                ui,
                "Type a search first. Then come back here to save it under a name.",
            );
        } else {
            theme::muted(ui, format!("Current search: {query}"));
        }
        ui.horizontal_wrapped(|ui| {
            accessible(
                ui.add(
                    egui::TextEdit::singleline(&mut self.profile_filter_name)
                        .hint_text("Name")
                        .margin(egui::vec2(8.0, 6.0))
                        .desired_width(200.0),
                ),
                "Name for the search",
            );
            let named = !query.is_empty() && !self.profile_filter_name.trim().is_empty();
            if ui
                .add_enabled(named, egui::Button::new("Save this search"))
                .clicked()
            {
                self.state
                    .save_current_search_filter(self.profile_filter_name.clone());
                if self.state.profile_issue.is_none() {
                    self.profile_filter_name.clear();
                }
            }
        });
        if let Some(issue) = &self.state.profile_issue {
            ui.colored_label(ui.visuals().error_fg_color, &issue.message);
        }
    }

    fn render_profile(&mut self, ui: &mut egui::Ui) {
        ui.label(theme::strong("Settings file"));
        ui.horizontal_wrapped(|ui| {
            accessible(
                ui.add(
                    egui::TextEdit::singleline(&mut self.state.profile_path)
                        .margin(egui::vec2(8.0, 6.0))
                        .desired_width((ui.available_width() - 80.0).max(120.0)),
                ),
                "Settings file",
            );
            if ui.button("Load").clicked() {
                self.state.load_profile();
            }
        });
        ui.label(theme::strong("Bookmarks"));
        for bookmark in &self.state.bookmarks {
            ui.horizontal_wrapped(|ui| {
                ui.label(&bookmark.name);
                ui.label(RichText::new(&bookmark.path).weak());
            });
        }
        ui.horizontal_wrapped(|ui| {
            for (text, hint, label, width) in [
                (
                    &mut self.profile_bookmark_name,
                    "Name",
                    "Bookmark name",
                    150.0,
                ),
                (
                    &mut self.profile_bookmark_path,
                    "Folder path",
                    "Bookmark path",
                    250.0,
                ),
            ] {
                accessible(
                    ui.add(
                        egui::TextEdit::singleline(text)
                            .hint_text(hint)
                            .margin(egui::vec2(8.0, 6.0))
                            .desired_width(width),
                    ),
                    label,
                );
            }
            if ui.button("Save bookmark").clicked() {
                self.state.save_bookmark(
                    self.profile_bookmark_name.clone(),
                    self.profile_bookmark_path.clone(),
                );
            }
        });
    }

    fn render_index_status(&mut self, ui: &mut egui::Ui) {
        let colors = theme::palette(ui);
        theme::card(ui, "Background service", |ui| {
            ui.horizontal_wrapped(|ui| {
                match &self.state.status {
                    None => theme::status(ui, colors.muted, "Waiting for an answer"),
                    Some(status) => match status.health {
                        ServiceHealth::Ready => theme::status(ui, colors.good, "Running"),
                        other => theme::status(ui, colors.warning, &format!("{other:?}")),
                    },
                };
                if ui.button("Refresh").clicked() {
                    self.refresh_status();
                }
            });
            if let Some(issue) = &self.state.service_issue {
                ui.colored_label(colors.error, service_issue_text(issue));
            }
            for volume in &self.state.volumes {
                ui.label(format!("{}  ·  {:?}", volume.root, volume.freshness));
                if let Some(reason) = &volume.dirty_reason {
                    ui.label(reason);
                }
            }
            if let Some(status) = &self.state.status {
                ui.collapsing("Technical details", |ui| {
                    if let Some(generation) = status.generation {
                        ui.label(format!("Index version {}", generation.get()));
                    }
                    ui.label(format!("Windows account {}", status.client_sid));
                });
            }
        });
        theme::card(ui, "Drives and folders", |ui| {
            if self.state.folder_roots.is_empty() && self.state.actions_enabled() {
                theme::muted(
                    ui,
                    "Nothing to search yet. Add a drive or folder in Settings.",
                );
            }
            for root in &self.state.folder_roots {
                ui.separator();
                let color = match root.freshness {
                    FolderRootFreshness::Offline => colors.warning,
                    FolderRootFreshness::Stale => colors.accent,
                    FolderRootFreshness::Fresh => colors.good,
                };
                location_row(ui, &root.path, |ui| {
                    theme::status(ui, color, freshness_text(root));
                });
                let offline = root.freshness == FolderRootFreshness::Offline;
                for part in root.detail.iter().flat_map(|detail| detail.split(" | ")) {
                    let text = detail_text(part);
                    // The last scan says nothing about a missing drive.
                    if !(offline && text == SCAN_COMPLETE) {
                        theme::muted(ui, text);
                    }
                }
                if offline {
                    ui.colored_label(
                        colors.warning,
                        "Reconnect it and select Refresh, or remove it in Settings.",
                    );
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_partly_readable_drive_is_not_shown_as_checking_forever() {
        let partial = "partial coverage: some entries were inaccessible";
        let stale = |detail: String| freshness_text(&FolderRootStatus::stale("c", "C:/", detail));
        assert_eq!(
            stale(format!("{partial} | last complete scan")),
            "Partly indexed"
        );
        for work in ["scanning", "scan queued"] {
            assert_eq!(stale(format!("{partial} | {work}")), "Checking for changes");
        }
        assert_eq!(stale("scan queued".into()), "Checking for changes");
        assert_eq!(
            freshness_text(&FolderRootStatus::fresh("c", "C:/")),
            "Up to date"
        );
    }
}
