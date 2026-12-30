//! Read-only explanation for a file that Windows reports as in use.
use super::*;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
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
    cancel: Arc<AtomicBool>,
    in_flight: Arc<std::sync::atomic::AtomicUsize>,
    cancelled: bool,
    note: Option<String>,
}
impl Drop for LockDialog {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}
impl LockDialog {
    fn cancel_pending(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        if matches!(self.result, Lookup::Pending(_)) {
            self.cancelled = true;
            self.result = Lookup::Ready(Err("Lock check cancelled.".into()));
        }
    }
}
fn lookup(
    host: Arc<dyn FileActions>,
    path: String,
    expected: Option<FileStamp>,
    in_flight: Arc<std::sync::atomic::AtomicUsize>,
) -> (Lookup, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::channel();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    in_flight.fetch_add(1, Ordering::Relaxed);
    struct Done(Arc<std::sync::atomic::AtomicUsize>);
    impl Drop for Done {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::Relaxed);
        }
    }
    std::thread::spawn(move || {
        let _done = Done(in_flight);
        let _ = tx.send(
            host.find_locks(&path, expected, &flag)
                .map(|result| (result, SystemTime::now())),
        );
    });
    (Lookup::Pending(rx), cancel)
}
impl FFinderGuiApp {
    pub(super) fn show_locks(&mut self, path: String, expected: Option<FileStamp>) {
        let Some(host) = self.file_actions.clone() else {
            return;
        };
        let path = windows_path(&path);
        let in_flight = self.lock_in_flight.clone();
        let waiting = in_flight.load(Ordering::Relaxed) > 0;
        let (result, cancel) = if waiting {
            (
                Lookup::Ready(Err(
                    "Waiting for Windows to finish the previous lock check…".into(),
                )),
                Arc::new(AtomicBool::new(true)),
            )
        } else {
            lookup(host, path.clone(), expected, in_flight.clone())
        };
        self.locks = Some(LockDialog {
            path,
            expected,
            result,
            cancel,
            in_flight,
            cancelled: waiting,
            note: None,
        });
    }
    pub(super) fn drive_locks(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.locks.as_mut() else {
            return;
        };
        if let Lookup::Pending(rx) = &dialog.result {
            match rx.try_recv() {
                Ok(result) => {
                    dialog.cancelled = false;
                    dialog.result = Lookup::Ready(result);
                }
                Err(TryRecvError::Disconnected) => {
                    dialog.cancelled = false;
                    dialog.result = Lookup::Ready(Err("The lock check stopped.".into()));
                }
                Err(TryRecvError::Empty) => ctx.request_repaint_after(Duration::from_millis(50)),
            }
        }
        let still_stopping = (dialog.cancelled || matches!(dialog.result, Lookup::Ready(Err(_))))
            && dialog.in_flight.load(Ordering::Relaxed) > 0;
        if still_stopping {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        let mut close = false;
        let mut refresh = false;
        let mut cancel_clicked = false;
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
                Lookup::Ready(Err(error)) if dialog.cancelled => {
                    ui.colored_label(ui.visuals().warn_fg_color, error);
                    if still_stopping {
                        ui.weak("Waiting for Windows to finish the previous request…");
                    }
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
                if matches!(dialog.result, Lookup::Pending(_)) {
                    cancel_clicked = ui.button("Cancel").clicked();
                } else {
                    refresh = ui
                        .add_enabled(!still_stopping, egui::Button::new("Refresh"))
                        .clicked();
                }
            });
        });
        if close || panel.should_close() {
            self.locks = None;
            return;
        }
        if cancel_clicked {
            dialog.cancel_pending();
        }
        if let Some(host) = self.file_actions.clone() {
            if refresh {
                dialog.cancel.store(true, Ordering::Relaxed);
                let (result, cancel) = lookup(
                    host.clone(),
                    dialog.path.clone(),
                    dialog.expected,
                    dialog.in_flight.clone(),
                );
                dialog.result = result;
                dialog.cancel = cancel;
                dialog.cancelled = false;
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

    #[test]
    fn cancel_stops_pending_lock_lookup_and_discards_late_reply() {
        use std::sync::atomic::AtomicBool;
        struct BlockingHost {
            started: mpsc::Sender<()>,
            release: std::sync::Mutex<Option<mpsc::Receiver<()>>>,
            saw_cancel: Arc<AtomicBool>,
        }
        impl FileActions for BlockingHost {
            fn find_locks(
                &self,
                _: &str,
                _: Option<FileStamp>,
                cancel: &AtomicBool,
            ) -> Result<LockReport, String> {
                let _ = self.started.send(());
                if let Some(rx) = self.release.lock().unwrap().take() {
                    let _ = rx.recv_timeout(Duration::from_secs(5));
                }
                self.saw_cancel.store(
                    cancel.load(std::sync::atomic::Ordering::Relaxed),
                    std::sync::atomic::Ordering::Relaxed,
                );
                Ok(LockReport {
                    holders: vec![LockHolder {
                        name: "LateApp".into(),
                        service: String::new(),
                        pid: 42,
                        started: 1,
                    }],
                    incomplete: false,
                })
            }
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
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let saw_cancel = Arc::new(AtomicBool::new(false));
        let host = Arc::new(BlockingHost {
            started: started_tx,
            release: std::sync::Mutex::new(Some(release_rx)),
            saw_cancel: saw_cancel.clone(),
        });
        let mut app = FFinderGuiApp::with_state(
            StartupErrorClient {
                error: GuiServiceError::transport("offline"),
            },
            FFinderGuiState::new(),
        );
        app.enable_file_actions(host);
        app.show_locks(r"C:\fixture\locked.txt".into(), None);
        started_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(matches!(
            app.locks.as_ref().unwrap().result,
            Lookup::Pending(_)
        ));
        app.locks.as_mut().unwrap().cancel_pending();
        assert!(matches!(
            app.locks.as_ref().unwrap().result,
            Lookup::Ready(Err(_))
        ));
        let _ = release_tx.send(());
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        while !saw_cancel.load(std::sync::atomic::Ordering::Relaxed)
            && std::time::Instant::now() < deadline
        {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(saw_cancel.load(std::sync::atomic::Ordering::Relaxed));
        let ctx = egui::Context::default();
        let _ = ctx.run(egui::RawInput::default(), |ctx| app.drive_locks(ctx));
        assert!(matches!(
            app.locks.as_ref().unwrap().result,
            Lookup::Ready(Err(ref msg)) if msg.to_lowercase().contains("cancel")
        ));
        // Closing/dropping LockDialog also sets its cancellation flag.
        let drop_flag = app.locks.as_ref().unwrap().cancel.clone();
        drop_flag.store(false, Ordering::Relaxed);
        app.locks = None;
        assert!(drop_flag.load(Ordering::Relaxed));
    }
}
