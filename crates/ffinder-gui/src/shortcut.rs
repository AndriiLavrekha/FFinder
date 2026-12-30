//! The keys that open the search window while another program is in use.
//! The tray registers them with Windows. This part keeps the choice.
use super::theme;
use super::*;
use std::fmt;

const ALT: u32 = 1;
const CONTROL: u32 = 2;
const SHIFT: u32 = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Shortcut {
    /// Modifier bits as Windows defines them.
    modifiers: u32,
    key: egui::Key,
}

impl Default for Shortcut {
    fn default() -> Self {
        Self {
            modifiers: CONTROL | ALT,
            key: egui::Key::F,
        }
    }
}

impl fmt::Display for Shortcut {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (bit, name) in [(CONTROL, "Ctrl+"), (ALT, "Alt+"), (SHIFT, "Shift+")] {
            if self.modifiers & bit != 0 {
                f.write_str(name)?;
            }
        }
        f.write_str(self.key.name())
    }
}

impl Shortcut {
    /// `None` for keys that programs need for themselves, such as Ctrl+C and
    /// Alt+F4, and for keys that have no fixed code.
    fn new(modifiers: u32, key: egui::Key) -> Option<Self> {
        let shortcut = Self { modifiers, key };
        (modifiers.count_ones() >= 2 && shortcut.key_code().is_some()).then_some(shortcut)
    }

    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.rsplit('+');
        let key = egui::Key::from_name(parts.next()?)?;
        let mut modifiers = 0;
        for part in parts {
            modifiers |= match part {
                "Ctrl" => CONTROL,
                "Alt" => ALT,
                "Shift" => SHIFT,
                _ => return None,
            };
        }
        Self::new(modifiers, key)
    }

    /// The virtual key code of Windows.
    fn key_code(self) -> Option<u32> {
        let name = self.key.name();
        match name.as_bytes() {
            [letter] if letter.is_ascii_alphanumeric() => Some(u32::from(*letter)),
            [b'F', number @ ..] => {
                let number: u32 = std::str::from_utf8(number).ok()?.parse().ok()?;
                (1..=12).contains(&number).then_some(0x6f + number)
            }
            b"Space" => Some(0x20),
            _ => None,
        }
    }
}

const OFF: &str = "off";

/// Reads the saved choice. Without one, or with a broken one, it is the default.
pub(super) fn from_preference(text: Option<&str>) -> Option<Shortcut> {
    match text {
        Some(OFF) => None,
        text => Some(text.and_then(Shortcut::parse).unwrap_or_default()),
    }
}

pub(super) fn to_preference(shortcut: Option<Shortcut>) -> String {
    shortcut.map_or_else(|| OFF.to_owned(), |shortcut| shortcut.to_string())
}

/// What the host can do with the shortcut.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) enum Support {
    /// This window has no tray icon that could listen for the keys.
    #[default]
    None,
    Working,
    /// Another program already uses the keys.
    Taken,
}

impl FFinderGuiApp {
    /// The host reacts to the keys of `wanted_shortcut`.
    pub const fn enable_shortcut(&mut self) {
        self.shortcut_support = shortcut::Support::Working;
    }

    /// Modifier bits and virtual key code to register with Windows now.
    #[must_use]
    pub fn wanted_shortcut(&self) -> Option<(u32, u32)> {
        // Windows would swallow the current keys while the user presses them.
        let shortcut = self.state.shortcut.filter(|_| !self.recording_shortcut)?;
        Some((shortcut.modifiers, shortcut.key_code()?))
    }

    pub const fn shortcut_registered(&mut self, registered: bool) {
        self.shortcut_support = if registered {
            shortcut::Support::Working
        } else {
            shortcut::Support::Taken
        };
    }

    fn choose_shortcut(&mut self, shortcut: Option<Shortcut>) {
        self.recording_shortcut = false;
        self.shortcut_support = Support::Working;
        self.state.shortcut = shortcut;
        self.state.persist_gui_preferences();
    }

    /// Takes the next key combination as the new shortcut.
    pub(super) fn record_shortcut(&mut self, ctx: &egui::Context) {
        if !self.recording_shortcut {
            return;
        }
        let pressed = ctx.input_mut(|input| {
            let mut pressed = None;
            input.events.retain(|event| match event {
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } => {
                    let bits = [
                        (modifiers.ctrl, CONTROL),
                        (modifiers.alt, ALT),
                        (modifiers.shift, SHIFT),
                    ];
                    let bits = bits.iter().filter(|(on, _)| *on).map(|(_, bit)| bit).sum();
                    pressed = Some((bits, *key));
                    false
                }
                _ => true,
            });
            pressed
        });
        match pressed {
            Some((0, egui::Key::Escape)) => self.recording_shortcut = false,
            Some((modifiers, key)) => {
                if let Some(shortcut) = Shortcut::new(modifiers, key) {
                    self.choose_shortcut(Some(shortcut));
                }
            }
            None => {}
        }
    }

    pub(super) fn render_shortcut(&mut self, ui: &mut egui::Ui) {
        let mut on = self.state.shortcut.is_some();
        ui.horizontal_wrapped(|ui| {
            if ui
                .checkbox(&mut on, "Open or hide FFinder from any program with")
                .changed()
            {
                self.choose_shortcut(on.then(Shortcut::default));
            }
            let Some(shortcut) = self.state.shortcut else {
                return;
            };
            if self.recording_shortcut {
                ui.label(theme::strong("Press the new keys…"));
                if ui.button("Cancel").clicked() {
                    self.recording_shortcut = false;
                }
            } else {
                let button = ui.button(theme::strong(shortcut.to_string()));
                if accessible(
                    button.on_hover_text("Change the shortcut"),
                    &format!("Change the shortcut {shortcut}"),
                )
                .clicked()
                {
                    self.recording_shortcut = true;
                }
            }
        });
        if self.recording_shortcut {
            theme::muted(
                ui,
                "Hold two of Ctrl, Alt and Shift and press a letter, a digit, Space or F1 to F12.",
            );
        } else if on && self.shortcut_support == Support::Taken {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "Another program already uses these keys. Choose others.",
            );
        }
        if self.file_actions.is_some() {
            ui.add_space(6.0);
            let mut mode = self.launcher.mode();
            ui.horizontal_wrapped(|ui| {
                ui.label("Shortcut opens:");
                let mut changed = false;
                changed |= ui
                    .radio_value(
                        &mut mode,
                        ffinder_user_profile::launcher::ShortcutMode::FullSearch,
                        "Full search (default)",
                    )
                    .changed();
                changed |= ui
                    .radio_value(
                        &mut mode,
                        ffinder_user_profile::launcher::ShortcutMode::CompactLauncher,
                        "Compact launcher",
                    )
                    .changed();
                if changed {
                    self.set_launcher_mode(mode);
                }
            });
            if let Some(warn) = self.launcher.mode_warning() {
                ui.colored_label(ui.visuals().warn_fg_color, warn);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts_survive_saving_and_reject_keys_for_typing() {
        let default = from_preference(None).unwrap();
        assert_eq!(default.to_string(), "Ctrl+Alt+F");
        for text in [
            "Ctrl+Alt+F",
            "Alt+Shift+Space",
            "Ctrl+Shift+1",
            "Ctrl+Alt+F12",
        ] {
            let shortcut = from_preference(Some(text));
            assert_eq!(to_preference(shortcut), text);
        }
        assert_eq!(from_preference(Some(&to_preference(None))), None);
        for text in [
            "",
            "F",
            "Shift+F",
            "Ctrl+C",
            "Alt+F4",
            "Ctrl+Alt+Enter",
            "Win+Alt+F",
            "Ctrl+Alt+F13",
            "Ctrl+",
        ] {
            assert_eq!(from_preference(Some(text)), Some(default), "{text}");
        }
    }

    #[test]
    fn key_codes_match_windows() {
        let codes = |text| {
            let shortcut = Shortcut::parse(text).unwrap();
            (shortcut.modifiers, shortcut.key_code().unwrap())
        };
        assert_eq!(codes("Ctrl+Alt+F"), (3, 0x46));
        assert_eq!(codes("Alt+Shift+0"), (5, 0x30));
        assert_eq!(codes("Ctrl+Alt+F1"), (3, 0x70));
        assert_eq!(codes("Ctrl+Shift+F12"), (6, 0x7b));
        assert_eq!(codes("Ctrl+Alt+Space"), (3, 0x20));
    }
}
