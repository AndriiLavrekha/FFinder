use super::{IpcRequest, accessible, egui, theme};
use ffinder_winfs_usn::{DriveType, classify_drive_root, discover_drive_roots};

struct Drive {
    path: String,
    removable: bool,
    selected: bool,
}

fn choice(path: String, kind: DriveType, first: bool) -> Option<Drive> {
    matches!(kind, DriveType::Fixed | DriveType::Removable).then_some(Drive {
        path,
        removable: kind == DriveType::Removable,
        selected: first && kind == DriveType::Fixed,
    })
}

pub(super) struct Setup {
    drives: Vec<Drive>,
    discovering: Option<std::thread::JoinHandle<Vec<Drive>>>,
    folders: String,
    exclusions: String,
    pub error: Option<String>,
}

impl Setup {
    pub fn new(first: bool) -> Self {
        let discovering = std::thread::Builder::new()
            .name("drive-discovery".into())
            .spawn(move || {
                discover_drive_roots()
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|root| {
                        choice(
                            root.as_str().into(),
                            classify_drive_root(&root).ok()?,
                            first,
                        )
                    })
                    .collect()
            })
            .ok();
        Self {
            drives: vec![],
            discovering,
            folders: String::new(),
            exclusions: "$Recycle.Bin\nSystem Volume Information".into(),
            error: None,
        }
    }

    fn paths(&self) -> Vec<String> {
        self.drives
            .iter()
            .filter(|d| d.selected)
            .map(|d| d.path.clone())
            .chain(lines(&self.folders))
            .collect()
    }

    /// Adds folders that the user dropped on the window.
    fn receive_dropped(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|input| input.raw.dropped_files.clone());
        for path in dropped.into_iter().filter_map(|file| file.path) {
            let text = path.to_string_lossy();
            if path.is_dir() && !lines(&self.folders).any(|line| line == text) {
                if !self.folders.is_empty() && !self.folders.ends_with('\n') {
                    self.folders.push('\n');
                }
                self.folders.push_str(&text);
                self.folders.push('\n');
            }
        }
    }

    pub fn render(&mut self, ui: &mut egui::Ui, ready: bool) -> Option<IpcRequest> {
        if self
            .discovering
            .as_ref()
            .is_some_and(|job| job.is_finished())
        {
            self.drives = self.discovering.take().unwrap().join().unwrap_or_default();
        }
        self.receive_dropped(ui.ctx());
        ui.heading("Choose what to search");
        theme::muted(
            ui,
            "FFinder reads names, sizes and dates in the places you choose, including all folders inside. It never reads what is in your files.",
        );
        theme::card(ui, "Drives", |ui| {
            if self.discovering.is_some() {
                ui.label("Looking for drives…");
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            } else if self.drives.is_empty() {
                ui.label("No local drives found. Add folders below.");
            }
            ui.horizontal_wrapped(|ui| {
                for drive in &mut self.drives {
                    let label = if drive.removable {
                        format!("{}  Removable", drive.path)
                    } else {
                        drive.path.clone()
                    };
                    ui.checkbox(&mut drive.selected, label);
                    ui.add_space(12.0);
                }
            });
        });
        theme::card(ui, "Only some folders", |ui| {
            theme::muted(
                ui,
                "Optional. Drop folders on this window, or type one full path per line. To search only part of a drive, uncheck the drive.",
            );
            accessible(
                ui.add(
                    egui::TextEdit::multiline(&mut self.folders)
                        .desired_rows(2)
                        .margin(egui::vec2(8.0, 6.0))
                        .desired_width(f32::INFINITY)
                        .hint_text("C:\\Projects\nD:\\Photos"),
                ),
                "Additional folders",
            );
        });
        theme::card(ui, "Leave out", |ui| {
            theme::muted(
                ui,
                "One rule per line for every place you add now: a name (node_modules), an ending (*.tmp) or a folder path inside the place (Users\\Shared).",
            );
            accessible(
                ui.add(
                    egui::TextEdit::multiline(&mut self.exclusions)
                        .desired_rows(3)
                        .margin(egui::vec2(8.0, 6.0))
                        .desired_width(f32::INFINITY),
                ),
                "Exclusions",
            );
        });
        let paths = self.paths();
        if let Some(message) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        let start = ui
            .add_enabled(
                ready && self.discovering.is_none() && !paths.is_empty(),
                theme::primary_button(ui, format!("Start indexing ({})", paths.len())),
            )
            .clicked();
        theme::muted(
            ui,
            "Windows protects some folders. Index status shows if any could not be read.",
        );
        start.then(|| IpcRequest::FolderSetup {
            paths,
            exclusions: lines(&self.exclusions).collect(),
        })
    }
}
fn lines(text: &str) -> impl Iterator<Item = String> + '_ {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_fixed_drives_are_preselected_on_first_run() {
        assert!(
            choice("C:\\".into(), DriveType::Fixed, true)
                .unwrap()
                .selected
        );
        assert!(
            !choice("D:\\".into(), DriveType::Removable, true)
                .unwrap()
                .selected
        );
        assert!(
            !choice("C:\\".into(), DriveType::Fixed, false)
                .unwrap()
                .selected
        );
        assert!(choice("N:\\".into(), DriveType::Remote, true).is_none());
        assert_eq!(
            lines(" C:\\work \r\n\nD:\\two words").collect::<Vec<_>>(),
            ["C:\\work", "D:\\two words"]
        );
    }
}
