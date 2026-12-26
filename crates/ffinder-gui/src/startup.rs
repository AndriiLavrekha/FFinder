//! Windows owns the startup setting. Read it when Settings opens, and never
//! change it as a side effect of loading or saving a search profile.
use super::{egui, theme};
use std::sync::mpsc::{self, Receiver, TryRecvError};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum StartupMode {
    Off,
    Window,
    Background,
}

/// Read with None, or apply a mode and return the verified registration.
pub type WindowsHandler<T> = fn(Option<T>) -> Result<T, String>;
pub type StartupHandler = WindowsHandler<StartupMode>;
pub type ExplorerHandler = WindowsHandler<bool>;

pub(super) struct WindowsSetting<T> {
    configure: WindowsHandler<T>,
    state: State<T>,
}

enum State<T> {
    Unchecked,
    Pending(Receiver<Result<T, String>>),
    Ready(T),
    Failed(String),
}

impl<T: Send + Copy + Eq + 'static> WindowsSetting<T> {
    pub fn new(configure: WindowsHandler<T>) -> Self {
        Self {
            configure,
            state: State::Unchecked,
        }
    }

    pub fn refresh(&mut self) {
        if !matches!(self.state, State::Pending(_)) {
            self.state = State::Unchecked;
        }
    }

    // Windows Installer can take several seconds. Serialize requests and
    // show the result only after Windows confirms the change.
    fn request(&mut self, desired: Option<T>, ctx: &egui::Context) {
        let configure = self.configure;
        let (send, receive) = mpsc::channel();
        let ctx = ctx.clone();
        self.state = match std::thread::Builder::new()
            .name("windows-setting".into())
            .spawn(move || {
                let _ = send.send(configure(desired));
                ctx.request_repaint();
            }) {
            Ok(_) => State::Pending(receive),
            Err(error) => State::Failed(format!("Could not access Windows settings. {error}")),
        };
    }

    pub fn render(&mut self, ui: &mut egui::Ui, edit: impl FnOnce(&mut egui::Ui, &mut T)) {
        if matches!(self.state, State::Unchecked) {
            self.request(None, ui.ctx());
        }
        if let State::Pending(receive) = &self.state {
            self.state = match receive.try_recv() {
                Ok(Ok(mode)) => State::Ready(mode),
                Ok(Err(message)) => State::Failed(message),
                Err(TryRecvError::Disconnected) => {
                    State::Failed("The settings check stopped early.".into())
                }
                Err(TryRecvError::Empty) => {
                    theme::muted(ui, "Waiting for Windows…");
                    return;
                }
            };
        }
        match &self.state {
            State::Ready(current) => {
                let mut mode = *current;
                edit(ui, &mut mode);
                if mode != *current {
                    self.request(Some(mode), ui.ctx());
                }
            }
            State::Failed(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
                if ui.button("Check again").clicked() {
                    self.request(None, ui.ctx());
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{FFinderGuiApp, FFinderGuiState, GuiPanel, GuiServiceError, StartupErrorClient};
    use std::time::{Duration, Instant};

    #[test]
    fn settings_can_change_startup_offline_and_reports_a_failed_change() {
        let mut app = FFinderGuiApp::with_state(
            StartupErrorClient {
                error: GuiServiceError::transport("offline"),
            },
            FFinderGuiState::new(),
        );
        app.set_startup_handler(Some(|desired| match desired {
            None => Ok(StartupMode::Background),
            Some(StartupMode::Background) => Err("Access denied".into()),
            Some(mode) => Ok(mode),
        }));
        app.open_panel(GuiPanel::Settings);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let frame = |app: &mut FFinderGuiApp, events| {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 900.0),
                )),
                events,
                ..Default::default()
            };
            ctx.run(input, |ctx| app.render_frame(ctx))
                .platform_output
                .accesskit_update
                .unwrap()
        };
        let settle = |app: &mut FFinderGuiApp| {
            let deadline = Instant::now() + Duration::from_secs(3);
            loop {
                let tree = frame(app, vec![]);
                if !matches!(app.startup.as_ref().unwrap().state, State::Pending(_)) {
                    return tree;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let mut tree = settle(&mut app);
        for (current, label) in [
            (StartupMode::Background, "Open the search window"),
            (StartupMode::Window, "Off"),
            (StartupMode::Off, "Run in the background"),
        ] {
            assert!(
                matches!(app.startup.as_ref().unwrap().state, State::Ready(mode) if mode == current)
            );
            let bounds = tree
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .unwrap_or_else(|| panic!("missing {label}"))
                .1
                .bounds()
                .unwrap();
            assert!(bounds.x0 >= 0.0 && bounds.x1 <= 480.0, "{label} is clipped");
            let pos = egui::pos2(
                (bounds.x0 + bounds.x1) as f32 / 2.0,
                (bounds.y0 + bounds.y1) as f32 / 2.0,
            );
            let click = |pressed| egui::Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: egui::Modifiers::NONE,
            };
            frame(
                &mut app,
                vec![egui::Event::PointerMoved(pos), click(true), click(false)],
            );
            tree = settle(&mut app);
        }
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.value() == Some("Access denied"))
        );
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Check again"))
        );
    }
}
