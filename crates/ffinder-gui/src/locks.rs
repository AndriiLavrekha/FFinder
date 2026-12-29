//! Read-only explanation for a file that Windows reports as in use.
use super::*;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, SystemTime};
#[derive(Debug, Clone)]
pub struct LockHolder {
    pub name: String,
    pub service: String,
    pub pid: u32,
    pub started: u64,
}
#[derive(Debug)]
pub struct LockReport {
    pub holders: Vec<LockHolder>,
    pub incomplete: bool,
}
impl LockReport {
    fn summary(&self) -> &'static str {
        if self.incomplete {
            "The list may be incomplete. Windows can hide some holders."
        } else if self.holders.is_empty() {
            "No applications reported. The file may still be in use."
        } else {
            "Refresh after closing the application or its file."
        }
    }
}
enum Lookup {
    Pending(Receiver<Result<(LockReport, SystemTime), String>>),
    Ready(Result<(LockReport, SystemTime), String>),
}
pub(super) struct LockDialog {
    path: String,
    expected: Option<FileStamp>,
    result: Lookup,
    note: Option<String>,
}
fn lookup(host: Arc<dyn FileActions>, path: String, expected: Option<FileStamp>) -> Lookup {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(
            host.find_locks(&path, expected)
                .map(|result| (result, SystemTime::now())),
        );
    });
    Lookup::Pending(rx)
}
impl FFinderGuiApp {
    pub(super) fn show_locks(&mut self, path: String, expected: Option<FileStamp>) {
        let Some(host) = self.file_actions.clone() else {
            return;
        };
        let path = windows_path(&path);
        let result = lookup(host, path.clone(), expected);
        self.locks = Some(LockDialog {
            path,
            expected,
            result,
            note: None,
        });
    }
    pub(super) fn drive_locks(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.locks.as_mut() else {
            return;
        };
        if let Lookup::Pending(rx) = &dialog.result {
            match rx.try_recv() {
                Ok(result) => dialog.result = Lookup::Ready(result),
                Err(TryRecvError::Disconnected) => {
                    dialog.result = Lookup::Ready(Err("The lock check stopped.".into()))
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
            }
        }
        let mut close = false;
        let mut refresh = false;
        let mut switch = None;
        let panel = egui::Modal::new(egui::Id::new("file_holders")).show(ctx, |ui| {
            ui.set_width((ctx.screen_rect().width() - 60.0).clamp(240.0, 480.0));
            ui.heading("What's using this file?");
            ui.add(egui::Label::new(&dialog.path).truncate())
                .on_hover_text(&dialog.path);
            match &dialog.result {
                Lookup::Pending(_) => {
                    ui.label("Checking with Windows…");
                }
                Lookup::Ready(Err(error)) => {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                Lookup::Ready(Ok((result, at))) => {
                    ui.label(result.summary());
                    ui.weak(format!(
                        "Checked {} seconds ago",
                        at.elapsed().unwrap_or_default().as_secs()
                    ));
                    egui::ScrollArea::vertical()
                        .max_height((ctx.screen_rect().height() - 190.0).max(85.0))
                        .min_scrolled_height((ctx.screen_rect().height() - 190.0).max(85.0))
                        .show(ui, |ui| {
                            for holder in &result.holders {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(format!("{} · PID {}", holder.name, holder.pid));
                                    if !holder.service.is_empty() {
                                        ui.weak(&holder.service);
                                    }
                                    if accessible(
                                        ui.button("Switch to window"),
                                        &format!("Switch to {} (PID {})", holder.name, holder.pid),
                                    )
                                    .clicked()
                                    {
                                        switch = Some(holder.clone());
                                    }
                                });
                            }
                        });
                }
            }
            if let Some(note) = &dialog.note {
                ui.colored_label(ui.visuals().warn_fg_color, note);
            }
            ui.horizontal(|ui| {
                close = ui.button("Close").clicked();
                refresh = ui
                    .add_enabled(
                        matches!(dialog.result, Lookup::Ready(_)),
                        egui::Button::new("Refresh"),
                    )
                    .clicked();
            });
        });
        if close || panel.should_close() {
            self.locks = None;
            return;
        }
        if let Some(host) = self.file_actions.clone() {
            if refresh {
                dialog.result = lookup(host.clone(), dialog.path.clone(), dialog.expected);
                dialog.note = None;
            }
            if let Some(holder) = switch {
                dialog.note = host.switch_to_holder(&holder).err();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_is_not_unlocked() {
        let empty = LockReport {
            holders: Vec::new(),
            incomplete: false,
        };
        assert!(empty.summary().contains("No applications reported"));
        let partial = LockReport {
            incomplete: true,
            ..empty
        };
        assert!(partial.summary().contains("incomplete"));
        assert_ne!(partial.summary(), "Unlocked");
    }
}
