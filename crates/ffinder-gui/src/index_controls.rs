//! Index controls share the existing asynchronous Settings request worker.
use super::*;
use ffinder_ipc::{IndexingAction, IndexingStatus};

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |time| time.as_secs())
}

#[derive(Default)]
pub(super) struct IndexControls {
    status: IndexingStatus,
    draft: Option<Draft>,
    notice: Option<String>,
}

struct Draft {
    id: String,
    text: String,
}

impl Draft {
    fn request(&self) -> IpcRequest {
        let entries = self
            .text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect();
        IpcRequest::FolderExclusions {
            id: self.id.clone(),
            exclusions: Some(entries),
        }
    }
}

impl IndexControls {
    pub(super) fn paused(&self) -> bool {
        self.status != IndexingStatus::Running
    }

    fn receive_exclusions(&mut self, id: &str, saving: bool, response: ServiceReply) -> bool {
        match response {
            Ok(IpcResponse::FolderExclusions {
                id: returned,
                exclusions,
            }) if returned == id => {
                if saving {
                    self.draft = None;
                    self.notice =
                        Some("Exclusions saved. Only this location will be checked.".into());
                    return true;
                }
                self.notice = None;
                self.draft = Some(Draft {
                    id: returned,
                    text: exclusions.join("\n"),
                });
            }
            Ok(IpcResponse::Error { message, .. }) => self.notice = Some(message),
            _ => self.notice = Some("Could not confirm exclusions. Refresh and try again.".into()),
        }
        false
    }

    pub(super) fn editor(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        ready: bool,
    ) -> Option<IpcRequest> {
        let draft = self.draft.as_mut().filter(|draft| draft.id == id)?;
        theme::muted(
            ui,
            "Leave out one name, ending such as *.tmp, or relative folder such as build/cache per line. Clear all lines to include everything.",
        );
        accessible(
            ui.add_enabled(
                ready,
                egui::TextEdit::multiline(&mut draft.text)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            ),
            "Location exclusions",
        );
        let mut request = None;
        let mut cancel = false;
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(ready, theme::primary_button(ui, "Save exclusions"))
                .clicked()
            {
                request = Some(draft.request());
            }
            cancel = ui.add_enabled(ready, egui::Button::new("Cancel")).clicked();
        });
        if cancel {
            self.notice = None;
            self.draft = None;
        }
        request
    }

    pub(super) fn show_notice(&self, ui: &mut egui::Ui) {
        if let Some(message) = &self.notice {
            ui.label(message);
        }
    }

    pub(super) fn editing(&self) -> bool {
        self.draft.is_some()
    }
}

impl FFinderGuiApp {
    pub(super) fn receive_indexing(&mut self, action: IndexingAction, reply: ServiceReply) {
        match reply {
            Ok(IpcResponse::Indexing(status)) => {
                self.index_controls.status = status;
                if action != IndexingAction::Status {
                    self.index_controls.notice = None;
                }
            }
            Ok(IpcResponse::Error { message, .. }) => self.index_controls.notice = Some(message),
            _ => {
                self.index_controls.notice =
                    Some("Indexing status unavailable. Refresh to try again.".into())
            }
        }
        self.submit_control(IpcRequest::FolderRoots);
    }

    pub(super) fn receive_exclusions(&mut self, id: &str, saving: bool, reply: ServiceReply) {
        if self.index_controls.receive_exclusions(id, saving, reply) {
            self.previous_rows.clear();
            self.state.clear_results();
            self.submit_search(0);
            self.refresh_status();
        }
    }

    pub(super) fn render_pause_notice(&mut self, ui: &mut egui::Ui) {
        let message = match self.index_controls.status {
            IndexingStatus::Running => return,
            IndexingStatus::Manual => "Indexing paused. Results may be out of date.".into(),
            IndexingStatus::Until(end) => {
                let minutes = end.saturating_sub(now()).div_ceil(60);
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_secs(1));
                if minutes == 0 {
                    if !self.control_pending && self.state.actions_enabled() {
                        self.submit_control(IpcRequest::Indexing(IndexingAction::Status));
                    }
                    "Checking indexing status. Results may be out of date.".into()
                } else {
                    format!("Indexing paused for {minutes} min. Results may be out of date.")
                }
            }
        };
        ui.horizontal_wrapped(|ui| {
            accessible(
                ui.colored_label(ui.visuals().warn_fg_color, &message),
                &message,
            );
            if ui
                .add_enabled(
                    !self.control_pending && self.state.actions_enabled(),
                    egui::Button::new("Resume indexing"),
                )
                .clicked()
            {
                self.submit_control(IpcRequest::Indexing(IndexingAction::Resume));
            }
        });
    }

    pub(super) fn render_pause_buttons(&mut self, ui: &mut egui::Ui, ready: bool) {
        if self.index_controls.paused() {
            return;
        }
        ui.horizontal_wrapped(|ui| {
            for (label, action) in [
                ("Pause for 15 min", IndexingAction::Pause15),
                ("Pause for 1 hour", IndexingAction::Pause60),
                ("Pause until resumed", IndexingAction::PauseUntilResumed),
            ] {
                if ui.add_enabled(ready, egui::Button::new(label)).clicked() {
                    self.submit_control(IpcRequest::Indexing(action));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn one_edit_round_trips_and_keeps_the_draft_after_a_failed_save() {
        let mut controls = IndexControls::default();
        let id = "first";
        let loaded = IpcResponse::FolderExclusions {
            id: id.into(),
            exclusions: vec!["private".into(), "*.tmp".into()],
        };
        assert!(!controls.receive_exclusions(id, false, Ok(loaded.clone())));
        let draft = controls.draft.as_mut().unwrap();
        assert_eq!(draft.text, "private\n*.tmp");
        draft.text = "build\n\n *.tmp \n".into();
        let request = draft.request();
        assert_eq!(
            request,
            IpcRequest::FolderExclusions {
                id: id.into(),
                exclusions: Some(vec!["build".into(), "*.tmp".into()]),
            }
        );
        assert!(!controls.receive_exclusions(id, true, Err(GuiServiceError::transport("offline"))));
        assert_eq!(controls.draft.as_ref().unwrap().request(), request);
        assert!(controls.receive_exclusions(id, true, Ok(loaded)));
        assert!(controls.draft.is_none());
    }

    #[test]
    fn paused_search_exposes_resume_and_the_time_limit_at_narrow_width() {
        let mut state = FFinderGuiState::new();
        state.connection_state = ConnectionState::Connected;
        let mut app = FFinderGuiApp::with_state(
            StartupErrorClient {
                error: GuiServiceError::transport("unused"),
            },
            state,
        );
        app.last_refresh_attempt = Some(std::time::Instant::now());
        let (tx, rx) = mpsc::channel();
        app.control.replies = rx;
        let (jobs, pending) = mpsc::sync_channel(3);
        app.control.requests = jobs;
        tx.send((
            IpcRequest::Indexing(IndexingAction::Pause15),
            Ok(IpcResponse::Indexing(IndexingStatus::Until(now() + 900))),
        ))
        .unwrap();
        app.receive_background();
        assert_eq!(pending.try_recv().unwrap().request, IpcRequest::FolderRoots);
        assert!(app.index_controls.paused());
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(480.0, 720.0),
            )),
            ..Default::default()
        };
        let output = ctx.run(input, |ctx| app.render_frame(ctx));
        let tree = output.platform_output.accesskit_update.unwrap();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, node)| node.label() == Some("Resume indexing")
                    && node.bounds().unwrap().x1 <= 480.0)
        );
        assert!(tree.nodes.iter().any(|(_, node)| {
            node.label()
                .is_some_and(|label| label.contains("15 min") && label.contains("out of date"))
        }));
    }
}
