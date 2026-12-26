//! File history is separate from the record of files opened in FFinder.
use super::*;
use ffinder_ipc::{FolderRootWatchEventKind as Kind, HistoryAction, HistoryPage};

#[derive(Default)]
pub(super) struct ActivityView {
    page: Option<HistoryPage>,
    error: Option<String>,
    older: bool,
}

impl ActivityView {
    pub fn receive(&mut self, action: HistoryAction, reply: ServiceReply) {
        self.page = None;
        self.error = None;
        self.older = matches!(action, HistoryAction::Before(n) if n != 0);
        match reply {
            Ok(IpcResponse::ChangeHistory(page)) => self.page = Some(page),
            Ok(IpcResponse::Error { message, .. }) => self.error = Some(message),
            _ => {
                self.error =
                    Some("File history unavailable. Check the connection and try again.".into())
            }
        }
    }

    fn show(&self, ui: &mut egui::Ui) -> Option<HistoryAction> {
        use HistoryAction::*;
        let mut action = None;
        let Some(page) = &self.page else {
            if let Some(error) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, error);
                ui.horizontal_wrapped(|ui| {
                    if ui.button("Check again").clicked() {
                        action = Some(Before(0));
                    }
                    if ui.button("Disable and clear history").clicked() {
                        action = Some(Disable);
                    }
                });
                return action;
            }
            theme::muted(ui, "Checking file history…");
            return Some(Before(0));
        };
        let mut enabled = page.enabled;
        if ui
            .checkbox(
                &mut enabled,
                "Keep file changes for up to 7 days on this PC",
            )
            .changed()
        {
            action = Some(if enabled { Enable } else { Disable });
        }
        theme::muted(
            ui,
            "Includes names and paths of deleted files. Turning this off clears the history. Up to 10,000 changes or 4 MB, whichever comes first.",
        );
        if page.enabled {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(if self.older {
                        "Newest changes"
                    } else {
                        "Refresh changes"
                    })
                    .clicked()
                {
                    action = Some(Before(0));
                }
                if page.more
                    && let Some(last) = page.events.last()
                    && ui.button("Older changes").clicked()
                {
                    action = Some(Before(last.id));
                }
                if ui.button("Clear history").clicked() {
                    action = Some(Clear);
                }
            });
            if page.truncated {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Some changes could not be retained.",
                );
            }
            if page.events.is_empty() {
                theme::muted(ui, "No changes recorded on this page.");
            }
            egui::ScrollArea::vertical()
                .id_salt(("activity", page.events.first().map(|e| e.id)))
                .max_height(280.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for event in &page.events {
                        let time = chrono::DateTime::from_timestamp(event.time as i64, 0)
                            .map(|t| {
                                t.with_timezone(&chrono::Local)
                                    .format("%b %d  %H:%M:%S")
                                    .to_string()
                            })
                            .unwrap_or_default();
                        let what = match event.kind {
                            Kind::Created => "Created",
                            Kind::Modified => "Modified",
                            Kind::Renamed => "Renamed",
                            Kind::Removed => "Deleted",
                            Kind::Online => "Monitoring resumed. Earlier changes may be missing.",
                            Kind::Offline | Kind::Overflow => "Some changes may have been missed.",
                        };
                        ui.horizontal(|ui| {
                            theme::muted(ui, time);
                            ui.label(what);
                            if !event.path.is_empty() {
                                ui.add(egui::Label::new(&event.path).truncate().selectable(true))
                                    .on_hover_text(&event.path);
                            }
                        });
                    }
                });
        }
        action
    }
}

impl FFinderGuiApp {
    pub(super) fn render_file_changes(&mut self, ui: &mut egui::Ui) {
        let ready = self.state.actions_enabled() && !self.control_pending;
        let action = ui.add_enabled_ui(ready, |ui| self.activity.show(ui)).inner;
        if ready && let Some(action) = action {
            self.submit_control(IpcRequest::ChangeHistory(action));
        }
    }
}
