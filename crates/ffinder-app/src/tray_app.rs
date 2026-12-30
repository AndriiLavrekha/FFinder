//! Tray role: per-user process hosting the tray icon and the HUD window.
//!
//! The HUD is the existing egui search window running inside this process;
//! closing it hides the viewport (state preserved) and the tray re-shows
//! it. The tray supervises the background service: probing status on a
//! background thread, spawning a portable user-process service with bounded
//! backoff when none is installed, and routing start/shutdown through the
//! elevation helper when an installed service exists.

#![cfg(windows)]

use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use eframe::egui;
use ffinder_gui::{FFinderGuiApp, RealGuiIpcClient};
use ffinder_ipc::{ClientIdentity, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport};

use crate::single_instance::{SingleInstance, TRAY_SINGLE_INSTANCE_NAME};
use crate::tray::{
    ServiceState, TrayAction, TrayController, TrayEvent, TrayMenuItem, TrayServiceMode,
};
use crate::tray_shell::{TrayMenuEntry, TrayMenuSnapshot, TrayShell};

const STATUS_POLL_INTERVAL: Duration = Duration::from_secs(3);
const FRAME_WAKE_INTERVAL: Duration = Duration::from_millis(500);
const SERVICE_EXIT_TIMEOUT: Duration = Duration::from_secs(5);

fn show_on_launch(args: &[String], show_at_login: impl FnOnce() -> bool) -> bool {
    // Explicit tray launches, including restarts after updates, stay quiet.
    args.is_empty() || (args == ["tray", "--login"] && show_at_login())
}

/// Runs the tray role; returns a process exit code.
pub fn run_tray_app(args: &[String]) -> i32 {
    crate::tray_shell::detach_private_console();
    let query = match args {
        [verb, folder] if verb == "search-here" => match ffinder_gui::explorer_query(folder) {
            Ok(query) => Some(query),
            Err(message) => {
                eprintln!("ffinder: {message}");
                return 2;
            }
        },
        _ => None,
    };
    let show_on_launch = query.is_some()
        || show_on_launch(args, || {
            crate::installed_startup::show_window().unwrap_or(false)
        });
    let instance = match SingleInstance::acquire(TRAY_SINGLE_INSTANCE_NAME) {
        Ok(instance) => instance,
        Err(error) => {
            eprintln!("ffinder tray: single-instance guard failed: {error}");
            return 1;
        }
    };
    if !instance.is_primary() {
        if query.is_some() {
            // Keep the existing search intact. Only the primary owns the tray.
            return match ffinder_gui::run_gui_app(
                crate::file_actions(),
                crate::startup_handler(),
                crate::explorer_handler(),
                query,
            ) {
                Ok(()) => 0,
                Err(error) => {
                    eprintln!("ffinder: {error}");
                    1
                }
            };
        }
        // Another tray owns this session: ask it to show the HUD and exit.
        let _ = instance.signal_show_hud();
        return 0;
    }

    let controller = TrayController::with_mode(TrayServiceMode::Portable);

    let (event_tx, event_rx) = mpsc::channel();
    let menu: TrayMenuSnapshot = Arc::new(Mutex::new(Vec::new()));
    let egui_ctx: Arc<Mutex<Option<(egui::Context, crate::tray_shell::HiddenWindow)>>> =
        Arc::new(Mutex::new(None));
    let wake_ctx = Arc::clone(&egui_ctx);
    let shell = match TrayShell::spawn(
        event_tx.clone(),
        Arc::clone(&menu),
        Box::new(move || {
            if let Ok(slot) = wake_ctx.lock()
                && let Some((ctx, window)) = slot.as_ref()
            {
                ctx.request_repaint();
                window.wake();
            }
        }),
    ) {
        Ok(shell) => shell,
        Err(message) => {
            eprintln!("ffinder tray: {message}");
            return 1;
        }
    };

    let client = match RealGuiIpcClient::default_local_service() {
        Ok(client) => client,
        Err(error) => {
            eprintln!("ffinder tray: IPC client setup failed: {error:?}");
            shell.shutdown();
            return 1;
        }
    };
    let (status_tx, status_rx) = mpsc::channel();
    let mut app = TrayHudApp {
        gui: FFinderGuiApp::new(client),
        controller,
        events: event_rx,
        status_results: status_rx,
        status_tx,
        probe_epoch: 0,
        menu,
        instance,
        shell: Some(shell),
        child: None,
        initial_probe: true,
        pending_spawn: None,
        next_status_poll: Instant::now(),
        exiting: false,
        missing_icon: false,
        hide_first_frame: !show_on_launch,
        shortcut: None,
    };
    app.gui.enable_shortcut();
    app.gui.set_startup_handler(crate::startup_handler());
    app.gui.set_explorer_handler(crate::explorer_handler());
    if let Some(actions) = crate::file_actions() {
        app.gui.enable_file_actions(actions);
    }
    if let Some(updater) = crate::updater::Updater::for_installed_copy() {
        app.gui.enable_updates(Arc::new(updater));
    }
    if show_on_launch {
        app.gui.on_hud_shown();
        if let Some(query) = query {
            app.gui.search_in_folder(query);
        }
    } else {
        app.gui.on_hud_hidden();
    }
    let viewport = app
        .gui
        .viewport()
        .with_visible(show_on_launch)
        // The first frame shows the window even when it starts hidden. Do
        // not take the focus from the program in use.
        .with_active(show_on_launch);
    let creation_ctx = Arc::clone(&egui_ctx);
    match eframe::run_native(
        "FFinder",
        ffinder_gui::window_options(viewport),
        Box::new(move |cc| {
            use raw_window_handle::HasWindowHandle;
            let window =
                crate::tray_shell::install_hidden_wake(cc.window_handle()?, FRAME_WAKE_INTERVAL)?;
            ffinder_gui::install_theme(&cc.egui_ctx);
            if let Ok(mut slot) = creation_ctx.lock() {
                *slot = Some((cc.egui_ctx.clone(), window));
            }
            Ok(Box::new(app))
        }),
    ) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("ffinder tray runtime error: {error}");
            1
        }
    }
}

struct TrayHudApp {
    gui: FFinderGuiApp,
    controller: TrayController,
    events: Receiver<TrayEvent>,
    status_results: Receiver<(u64, TrayEvent)>,
    status_tx: Sender<(u64, TrayEvent)>,
    probe_epoch: u64,
    menu: TrayMenuSnapshot,
    instance: SingleInstance,
    shell: Option<TrayShell>,
    child: Option<std::process::Child>,
    initial_probe: bool,
    pending_spawn: Option<Instant>,
    next_status_poll: Instant,
    exiting: bool,
    missing_icon: bool,
    hide_first_frame: bool,
    /// The keys last sent to the tray thread.
    shortcut: Option<(u32, u32)>,
}

impl eframe::App for TrayHudApp {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        // Close means hide: the tray owns the process lifetime.
        if !self.exiting && ctx.input(|input| input.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.dispatch(TrayEvent::HudCloseRequested, ctx);
        }

        // The window library shows the window after the first frame, then runs
        // the commands of that frame.
        if std::mem::take(&mut self.hide_first_frame) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        }

        // A second `ffinder tray` invocation asks us to surface the HUD.
        if self.instance.take_show_hud_signal(Duration::ZERO) {
            self.execute(TrayAction::ShowHud, ctx);
        }

        while let Ok(event) = self.events.try_recv() {
            if event == TrayEvent::IconUnavailable {
                self.missing_icon = true;
            }
            if event == TrayEvent::IconRestored {
                self.missing_icon = false;
            }
            if let TrayEvent::ShortcutRegistered(registered) = event {
                self.gui.shortcut_registered(registered);
            }
            // Route ShortcutPressed by FFLNC mode before the focused-window hide rule.
            if event == TrayEvent::ShortcutPressed {
                let compact = self.gui.shortcut_mode()
                    == ffinder_user_profile::launcher::ShortcutMode::CompactLauncher;
                if compact {
                    if self.gui.has_active_confirmation() {
                        self.show_hud_window(ctx);
                    } else if self.gui.is_launcher_open() {
                        self.gui.close_launcher_and_restore(ctx);
                    } else {
                        let was_hidden = self.gui.is_hud_hidden();
                        self.gui.open_launcher(was_hidden);
                        self.show_hud_window(ctx);
                    }
                    continue;
                }
                if !self.gui.is_hud_hidden()
                    && ctx.input(|input| input.viewport().focused == Some(true))
                {
                    self.dispatch(TrayEvent::HudCloseRequested, ctx);
                    continue;
                }
            }
            self.dispatch(event, ctx);
        }
        while let Ok((epoch, event)) = self.status_results.try_recv() {
            if epoch != self.probe_epoch {
                continue;
            }
            let TrayEvent::StatusPollCompleted(state) = event else {
                self.probe_epoch = self.probe_epoch.wrapping_add(1);
                self.dispatch(event, ctx);
                continue;
            };
            // A service can outlive a crashed tray. Reattach before
            // considering a new child.
            if std::mem::take(&mut self.initial_probe) && state == ServiceState::Unavailable {
                self.pending_spawn = Some(Instant::now());
            }
            if matches!(state, ServiceState::Running { .. })
                && self.child.is_none()
                && self.controller.service_state() != ServiceState::Restarting
            {
                self.pending_spawn = None;
            }
            self.dispatch(TrayEvent::StatusPollCompleted(state), ctx);
        }

        // Portable child supervision: an exited child triggers backoff
        // respawn through the controller.
        if let Some(child) = self.child.as_mut()
            && let Ok(Some(_status)) = child.try_wait()
        {
            self.child = None;
            self.dispatch(TrayEvent::ChildServiceExited, ctx);
        }
        if let Some(due) = self.pending_spawn
            && self.child.is_none()
            && Instant::now() >= due
        {
            self.pending_spawn = None;
            self.spawn_portable_service(ctx);
        }

        if Instant::now() >= self.next_status_poll {
            self.next_status_poll = Instant::now() + STATUS_POLL_INTERVAL;
            self.spawn_status_probe(ctx);
        }

        if self.missing_icon {
            egui::TopBottomPanel::top("tray_recovery").show(ctx, |ui| {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "Windows could not restore the tray icon. Exit and reopen FFinder.",
                );
                if ui.button("Exit FFinder").clicked() {
                    self.execute(TrayAction::ExitTray, ctx);
                }
            });
        }
        self.publish_menu();
        let wanted = self.gui.wanted_shortcut();
        if self.shortcut != wanted
            && let Some(shell) = &self.shell
        {
            shell.set_shortcut(wanted);
            self.shortcut = wanted;
        }
        eframe::App::update(&mut self.gui, ctx, frame);
        if let Some(version) = self
            .gui
            .take_update_announcement(ctx, crate::tray_shell::accepts_notifications)
            && let Some(shell) = &self.shell
        {
            shell.notify(
                &format!("FFinder {version} is available"),
                "Select this message to see your options.",
            );
        }
        if self.gui.take_update_exit() {
            self.execute(TrayAction::ExitTray, ctx);
        }
        ctx.request_repaint_after(FRAME_WAKE_INTERVAL);
    }

    /// Exiting closes all of FFinder, so nothing keeps indexing unseen.
    fn on_exit(&mut self) {
        self.gui.save_window_geometry();
        // This also reaches a service that an earlier tray started.
        if let Err(error) = send_service_request(IpcRequest::Shutdown) {
            eprintln!("ffinder tray: service shutdown failed: {error:?}");
        }
        if let Some(child) = self.child.as_mut() {
            wait_or_kill(child, SERVICE_EXIT_TIMEOUT);
        }
    }
}

/// A service that is still starting cannot receive the shutdown request.
fn wait_or_kill(child: &mut std::process::Child, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !matches!(child.try_wait(), Ok(None)) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = child.kill();
    let _ = child.wait();
}

impl TrayHudApp {
    fn dispatch(&mut self, event: TrayEvent, ctx: &egui::Context) {
        let previous = self.controller.service_state();
        for action in self.controller.handle_event(event) {
            self.execute(action, ctx);
        }
        if self.controller.service_state() != previous
            || matches!(event, TrayEvent::ShutdownFinished(_))
        {
            self.gui.refresh_status();
        }
    }

    fn show_hud_window(&mut self, ctx: &egui::Context) {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        if ctx.input(|input| input.viewport().minimized) == Some(true) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        // Put the caret back in the search box so a reopened HUD is
        // immediately typeable; results and selection are retained.
        self.gui.on_hud_shown();
    }

    fn execute(&mut self, action: TrayAction, ctx: &egui::Context) {
        match action {
            TrayAction::ShowHud => {
                // Ordinary Show requests always reveal full search, not the compact launcher.
                self.gui.dismiss_launcher_for_full_search();
                self.show_hud_window(ctx);
            }
            TrayAction::ShowDiagnostics => self.gui.show_diagnostics(),
            TrayAction::HideHud => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.gui.on_hud_hidden();
            }
            TrayAction::PollStatus => {
                self.next_status_poll = Instant::now() + STATUS_POLL_INTERVAL;
                self.spawn_status_probe(ctx);
            }
            TrayAction::SpawnServiceAfter(delay) => {
                self.pending_spawn = Some(Instant::now() + delay);
            }
            TrayAction::SendIpcShutdown => {
                self.pending_spawn = None;
                self.probe_epoch = self.probe_epoch.wrapping_add(1);
                self.initial_probe = false;
                let epoch = self.probe_epoch;
                let results = self.status_tx.clone();
                let ctx = ctx.clone();
                std::thread::spawn(move || {
                    let accepted = matches!(
                        send_service_request(IpcRequest::Shutdown),
                        Ok(IpcResponse::ShutdownAccepted)
                    );
                    let _ = results.send((epoch, TrayEvent::ShutdownFinished(accepted)));
                    ctx.request_repaint();
                });
            }
            TrayAction::RunElevatedAdminShutdown => {
                run_elevated_helper("admin shutdown");
            }
            TrayAction::RunElevatedServiceStart => {
                run_elevated_helper("admin service start");
            }
            TrayAction::ExitTray => {
                if self.gui.file_operation_active() || crate::file_actions::change_active() {
                    self.gui.report_exit_blocked();
                    self.execute(TrayAction::ShowHud, ctx);
                    return;
                }
                self.exiting = true;
                if let Some(shell) = self.shell.take() {
                    shell.shutdown();
                }
                // `on_exit` stops the service, which can take a moment.
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn spawn_portable_service(&mut self, ctx: &egui::Context) {
        if self.controller.mode() != TrayServiceMode::Portable || self.child.is_some() {
            return;
        }
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        match std::env::current_exe().map(|exe| {
            std::process::Command::new(exe)
                .creation_flags(CREATE_NO_WINDOW)
                .arg("service")
                .spawn()
        }) {
            Ok(Ok(child)) => {
                self.child = Some(child);
            }
            Ok(Err(error)) => {
                eprintln!("ffinder tray: service spawn failed: {error}");
                // Retry with the same delays as a service that stopped early.
                self.dispatch(TrayEvent::ChildServiceExited, ctx);
            }
            Err(error) => {
                eprintln!("ffinder tray: current_exe failed: {error}");
            }
        }
    }

    fn spawn_status_probe(&self, ctx: &egui::Context) {
        if matches!(
            self.controller.service_state(),
            ServiceState::ShuttingDown | ServiceState::Restarting
        ) {
            return;
        }
        let epoch = self.probe_epoch;
        let results = self.status_tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let state = match send_service_request(IpcRequest::Status) {
                Ok(IpcResponse::Status(status)) => ServiceState::Running {
                    generation: status.generation.map_or(0, |generation| generation.get()),
                },
                _ => ServiceState::Unavailable,
            };
            let _ = results.send((epoch, TrayEvent::StatusPollCompleted(state)));
            ctx.request_repaint();
        });
    }

    fn publish_menu(&self) {
        let entries: Vec<TrayMenuEntry> = self
            .controller
            .menu()
            .into_iter()
            .map(|item| TrayMenuEntry {
                item,
                label: menu_label(item, &self.controller),
                enabled: item != TrayMenuItem::ServiceStatusLabel,
            })
            .collect();
        if let Ok(mut snapshot) = self.menu.lock() {
            *snapshot = entries;
        }
    }
}

fn menu_label(item: TrayMenuItem, controller: &TrayController) -> String {
    match item {
        TrayMenuItem::ShowHud => "Show search window".to_string(),
        TrayMenuItem::HideHud => "Hide search window".to_string(),
        TrayMenuItem::Diagnostics => "Index status".to_string(),
        TrayMenuItem::RefreshReconnect => "Refresh connection".to_string(),
        TrayMenuItem::ServiceStatusLabel => controller.status_label(),
        TrayMenuItem::StartService => "Start service".to_string(),
        TrayMenuItem::RestartService => "Restart service".to_string(),
        TrayMenuItem::ShutDownServer => "Shut down server".to_string(),
        TrayMenuItem::ExitTray => "Exit FFinder".to_string(),
    }
}

pub(crate) fn send_service_request(
    request: IpcRequest,
) -> Result<IpcResponse, ffinder_ipc::PipeTransportError> {
    let pipe = NamedPipeName::for_current_user()?;
    let sid = ffinder_ipc::current_process_user_sid()?;
    NamedPipeTransport::send_request(&pipe, ClientIdentity::local_user(sid), request)
}

fn run_elevated_helper(arguments: &str) {
    let Ok(exe) = std::env::current_exe() else {
        eprintln!("ffinder tray: current_exe failed for elevation helper");
        return;
    };
    let verb = wide_null("runas");
    let file = wide_null(&exe.to_string_lossy());
    let params = wide_null(arguments);
    // SAFETY: all strings are NUL-terminated UTF-16 living across the call;
    // ShellExecuteW with the runas verb triggers the UAC consent prompt,
    // which is the user-facing authorization gate for elevated actions.
    unsafe {
        let _ = shell_exec_sys::ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            params.as_ptr(),
            std::ptr::null(),
            shell_exec_sys::SW_SHOWNORMAL,
        );
    }
}

fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

mod shell_exec_sys {
    use std::ffi::c_void;

    pub const SW_SHOWNORMAL: i32 = 1;

    #[link(name = "shell32")]
    unsafe extern "system" {
        pub fn ShellExecuteW(
            hwnd: *mut c_void,
            lpOperation: *const u16,
            lpFile: *const u16,
            lpParameters: *const u16,
            lpDirectory: *const u16,
            nShowCmd: i32,
        ) -> *mut c_void;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_installed_login_consults_the_window_preference() {
        assert!(show_on_launch(&[], || unreachable!()));
        assert!(!show_on_launch(&["tray".into()], || unreachable!()));
        let login = ["tray".into(), "--login".into()];
        assert!(show_on_launch(&login, || true));
        assert!(!show_on_launch(&login, || false));
    }

    #[test]
    fn a_service_that_does_not_stop_is_ended_after_the_timeout() {
        let mut child = std::process::Command::new("ping")
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        wait_or_kill(&mut child, Duration::from_millis(100));
        assert!(start.elapsed() < Duration::from_secs(10));
        assert!(child.try_wait().unwrap().is_some());
    }
}
