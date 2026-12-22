use super::{IpcRequest, accessible, egui};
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

    pub fn render(&mut self, ui: &mut egui::Ui, ready: bool) -> Option<IpcRequest> {
        ui.heading("Choose what to index");
        ui.label("Search by filename and path. FFinder scans subfolders and can save file metadata in your local cache. File contents stay out of the index.");
        ui.add_space(6.0);
        ui.strong("1   Select drives");
        if self
            .discovering
            .as_ref()
            .is_some_and(|job| job.is_finished())
        {
            self.drives = self.discovering.take().unwrap().join().unwrap_or_default();
        }
        if self.discovering.is_some() {
            ui.label("Looking for drives…");
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        } else if self.drives.is_empty() {
            ui.label("No local drives detected. Enter locations below.");
        }
        ui.horizontal_wrapped(|ui| {
            for drive in &mut self.drives {
                let kind = if drive.removable {
                    "Removable"
                } else {
                    "Local"
                };
                ui.checkbox(&mut drive.selected, format!("{}  {kind}", drive.path));
            }
        });
        ui.strong("2   Add individual folders (optional)");
        ui.label(
            "One full path per line. To index only part of a drive, uncheck that drive first.",
        );
        accessible(
            ui.add(
                egui::TextEdit::multiline(&mut self.folders)
                    .desired_rows(2)
                    .desired_width(f32::INFINITY)
                    .hint_text("C:\\Projects\nD:\\Photos"),
            ),
            "Additional folders",
        );
        ui.strong("3   Exclude files and folders");
        ui.label("One rule per line for every new location. Use a name anywhere (node_modules), an extension (*.tmp) or a relative path prefix (Users\\Shared). Matching ignores case.");
        accessible(
            ui.add(
                egui::TextEdit::multiline(&mut self.exclusions)
                    .desired_rows(3)
                    .desired_width(f32::INFINITY),
            ),
            "Exclusions",
        );
        let paths = self.paths();
        ui.label(
            "Protected folders and scan limits can leave gaps. Check Diagnostics for coverage.",
        );
        if let Some(message) = &self.error {
            ui.colored_label(ui.visuals().error_fg_color, message);
        }
        let start = ui
            .add_enabled(
                ready && self.discovering.is_none() && !paths.is_empty(),
                egui::Button::new(format!("Start indexing ({})", paths.len())),
            )
            .clicked();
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
