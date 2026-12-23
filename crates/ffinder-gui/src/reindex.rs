use super::{FFinderGuiApp, FolderRootFreshness, IpcRequest, IpcResponse, ServiceReply, egui};
use std::collections::VecDeque;

#[derive(Default)]
pub(super) struct Reindex {
    pending: VecDeque<String>,
    total: usize,
    entries: usize,
    warnings: Vec<String>,
}

impl FFinderGuiApp {
    pub(super) fn start_reindex(&mut self) {
        if self.control_pending {
            return;
        }
        self.reindex = Some(Reindex::default());
        self.reindex_notice = None;
        // Get the current list from the host, including changes made by the CLI.
        self.submit_control(IpcRequest::FolderRoots);
    }

    pub(super) fn receive_reindex(&mut self, request: IpcRequest, reply: ServiceReply) {
        let run = self.reindex.as_mut().expect("active reindex");
        match request {
            IpcRequest::FolderRoots => {
                let Ok(IpcResponse::FolderRoots { roots }) = &reply else {
                    self.state.receive_roots(reply);
                    self.reindex = None;
                    self.reindex_notice =
                        Some("Could not load locations. Reconnect and try again.".into());
                    return;
                };
                run.pending = roots.iter().map(|root| root.id.clone()).collect();
                run.total = run.pending.len();
                self.state.receive_roots(reply);
            }
            IpcRequest::FolderRootRebuild { .. } => {
                let id = run.pending.pop_front().expect("requested root");
                if let Ok(IpcResponse::FolderRootRebuilt {
                    root,
                    indexed_entries,
                    ..
                }) = &reply
                    && root.id == id
                {
                    run.entries += indexed_entries;
                    let detail = root.detail.as_deref().unwrap_or_default();
                    if root.freshness == FolderRootFreshness::Offline
                        || detail.contains("partial coverage")
                        || detail.contains("snapshot unavailable")
                        || detail.contains("could not be cleared")
                    {
                        run.warnings.push(format!("{id} — {detail}"));
                    }
                }
                self.state.receive_folder_action(request, reply);
                if let Some(issue) = self.state.folder_root_issue.take() {
                    run.warnings.push(format!("{id} — {issue}"));
                }
            }
            _ => unreachable!("reindex owns the control lane"),
        }
        if let Some(id) = run.pending.front().cloned() {
            self.submit_control(IpcRequest::FolderRootRebuild { id, force: true });
        } else {
            let notice = if run.total == 0 {
                "No locations configured.".into()
            } else if run.warnings.is_empty() {
                format!(
                    "Rescan complete. {} {}, {} {}.",
                    run.total,
                    if run.total == 1 {
                        "location"
                    } else {
                        "locations"
                    },
                    run.entries,
                    if run.entries == 1 { "entry" } else { "entries" }
                )
            } else {
                format!(
                    "Rescan finished with warnings for {} of {} locations.\n{}",
                    run.warnings.len(),
                    run.total,
                    run.warnings.join("\n")
                )
            };
            self.reindex = None;
            self.reindex_notice = Some(notice);
            self.deferred_refresh = true;
        }
    }

    pub(super) fn render_reindex_button(&mut self, ui: &mut egui::Ui, ready: bool) {
        let enabled = ready && !self.state.folder_roots.is_empty();
        if ui
            .add_enabled(enabled, egui::Button::new("Rescan all"))
            .on_hover_text("Read every place again and remove outdated results.")
            .clicked()
        {
            self.start_reindex();
        }
    }

    pub(super) fn render_reindex_progress(&self, ui: &mut egui::Ui) {
        if let Some(run) = &self.reindex {
            if let Some(id) = run.pending.front() {
                ui.label(format!(
                    "Scanning {} of {}: {}",
                    run.total - run.pending.len() + 1,
                    run.total,
                    self.state.location_path(id)
                ));
            } else {
                ui.label("Loading locations…");
            }
        }
        if let Some(notice) = &self.reindex_notice {
            ui.label(notice);
        }
    }
}
