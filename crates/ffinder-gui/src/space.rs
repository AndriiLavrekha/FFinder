//! Shows what fills a drive: the largest contents of one folder as bars.
use super::search_view::{RowMenu, RowRequest, count_text, row_menu};
use super::theme::{self, icon};
use super::*;
use egui::{Align, Layout, RichText};
use ffinder_core_model::ItemKind;

const ROW_HEIGHT: f32 = 40.0;
const PAGE_WIDTH: f32 = 960.0;
/// The index needs a moment to notice recycled files.
const RELOAD_DELAY: std::time::Duration = std::time::Duration::from_secs(3);

struct Entry {
    path: String,
    kind: ItemKind,
    /// `None` until it is counted.
    bytes: Option<u64>,
}

#[derive(Default)]
pub(super) struct Space {
    /// `None` shows all locations.
    folder: Option<String>,
    entries: Vec<Entry>,
    /// There are smaller items that are not listed.
    more: bool,
    /// Folders to read. The first one is being read.
    waiting: std::collections::VecDeque<String>,
    issue: Option<String>,
    pub reload_at: Option<std::time::Instant>,
}

/// The query for everything directly inside a folder.
fn contents_query(folder: &str) -> String {
    format!("in:\"{folder}\"")
}

fn without_end(path: &str) -> &str {
    path.trim_end_matches(['/', '\\'])
}

/// The names from a location down to a folder, each with its path.
fn trail(location: &str, folder: &str) -> Vec<(String, String)> {
    let start = without_end(location);
    let mut trail = vec![(windows_path(location), location.to_owned())];
    let mut path = start.to_owned();
    for name in folder[start.len().min(folder.len())..]
        .split(['/', '\\'])
        .filter(|name| !name.is_empty())
    {
        path = format!("{path}/{name}");
        trail.push((name.to_owned(), path.clone()));
    }
    trail
}

pub(super) fn is_inside(folder: &str, location: &str) -> bool {
    let (folder, location) = (folder.to_lowercase(), location.to_lowercase());
    let location = without_end(&location);
    without_end(&folder)
        .strip_prefix(location)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\']))
}

impl Space {
    fn receive(&mut self, query: &str, response: ServiceReply) {
        let Some(folder) = self.waiting.pop_front() else {
            return;
        };
        if query != contents_query(&folder) {
            // The user went on before the answer came.
            self.waiting.push_front(folder);
            return;
        }
        let (rows, more) = match response {
            Ok(IpcResponse::Search {
                rows, next_offset, ..
            }) => (rows, next_offset.is_some()),
            Ok(IpcResponse::Error { message, .. }) => {
                self.issue = Some(message);
                return;
            }
            _ => {
                self.issue = Some("The service did not answer. Refresh to try again.".into());
                return;
            }
        };
        let size = |row: &ffinder_query_engine::SearchResultRow| {
            row.metadata().map_or(0, |metadata| metadata.size_bytes)
        };
        if self.folder.is_none() {
            let total = rows.iter().map(size).fold(0, u64::saturating_add);
            for entry in &mut self.entries {
                if entry.path == folder {
                    entry.bytes = Some(total);
                }
            }
            self.entries.sort_by_key(|entry| !entry.bytes.unwrap_or(0));
        } else {
            self.more = more;
            self.entries = rows
                .iter()
                .map(|row| Entry {
                    path: row.path().to_owned(),
                    kind: row.metadata().map_or(ItemKind::Other, |it| it.kind),
                    bytes: Some(size(row)),
                })
                .collect();
        }
    }
}

impl FFinderGuiApp {
    /// Opens the page for a folder, or for all locations.
    pub(super) fn open_space(&mut self, folder: Option<String>) {
        self.state.panel = GuiPanel::Space;
        let same = self.space.folder == folder;
        let locations = || self.state.folder_roots.iter().map(|root| root.path.clone());
        let waiting = match &folder {
            Some(folder) => [folder.clone()].into(),
            None => locations().collect(),
        };
        // Keep the list while it is read again.
        let entries = if same {
            std::mem::take(&mut self.space.entries)
        } else {
            Vec::new()
        };
        self.space = Space {
            more: same && self.space.more,
            folder,
            entries,
            waiting,
            ..Default::default()
        };
        if self.space.folder.is_none() {
            let known = std::mem::take(&mut self.space.entries);
            let bytes = |path: &str| known.iter().find(|entry| entry.path == path)?.bytes;
            self.space.entries = locations()
                .map(|path| Entry {
                    bytes: bytes(&path),
                    path,
                    kind: ItemKind::Directory,
                })
                .collect();
        }
        self.read_next_folder();
    }

    fn read_next_folder(&mut self) {
        // One request at a time. Its reply starts the next one.
        if self.details_pending {
            return;
        }
        if let Some(request) = self.duplicate_request() {
            self.details_pending = self.details.submit(IpcRequest::Search(request));
        } else if let Some(folder) = self.space.waiting.front() {
            self.details_pending = self.details.submit(IpcRequest::Search(SearchRequest {
                query: contents_query(folder),
                page: PageSpec {
                    offset: 0,
                    limit: MAX_SEARCH_ROWS,
                },
                cancellation_id: None,
                sort: Some(SortOrder {
                    field: GuiSortColumn::Size,
                    descending: true,
                }),
                preferred: Vec::new(),
            }));
        }
    }

    pub(super) fn drive_space(&mut self, ctx: &egui::Context) {
        while let Ok((request, response)) = self.details.replies.try_recv() {
            self.details_pending = false;
            let IpcRequest::Search(request) = request else {
                continue;
            };
            // Only the duplicate search lists all files.
            if request.query.is_empty() {
                self.receive_duplicate_files(ctx, &request.page, response);
            } else {
                self.space.receive(&request.query, response);
            }
        }
        if self.state.panel != GuiPanel::Space {
            return;
        }
        self.read_next_folder();
        if self.details_pending {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        if let Some(due) = self.space.reload_at {
            let remaining = due.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                self.open_space(self.space.folder.clone());
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
    }

    pub(super) fn reload_space_soon(&mut self) {
        self.space.reload_at = Some(std::time::Instant::now() + RELOAD_DELAY);
    }

    pub(super) fn render_space(&mut self, ctx: &egui::Context) {
        let fill = egui::Frame::new().fill(ctx.style().visuals.panel_fill);
        egui::TopBottomPanel::top("space_header")
            .frame(fill.inner_margin(egui::Margin::symmetric(16, 10)))
            .show(ctx, |ui| self.render_space_header(ui));
        egui::CentralPanel::default()
            .frame(fill.inner_margin(egui::Margin::symmetric(16, 0)))
            .show(ctx, |ui| {
                self.render_notices(ui);
                self.render_space_entries(ui);
            });
    }

    fn render_space_header(&mut self, ui: &mut egui::Ui) {
        let mut open = None;
        ui.horizontal(|ui| {
            let back = theme::show_icon_button(ui, icon::BACK, "Back to search");
            let escape = self.recycle.is_none()
                && ui.input(|input| input.key_pressed(egui::Key::Escape))
                && !egui::Popup::is_any_open(ui.ctx());
            if back.clicked() || escape {
                self.open_panel(GuiPanel::Search);
            }
            ui.label(theme::strong("Disk space").size(16.0));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if theme::show_icon_button(ui, icon::REFRESH, "Read again").clicked() {
                    open = Some(self.space.folder.clone());
                }
                let find = ui.button("Find duplicates");
                if find.on_hover_text("Reads large files in this place that have the same size, and compares them.").clicked() {
                    self.find_duplicates(self.space.folder.clone());
                }
            });
        });
        let folder = self.space.folder.as_deref();
        let location = folder.and_then(|folder| {
            let roots = self.state.folder_roots.iter();
            roots
                .filter(|root| is_inside(folder, &root.path))
                .max_by_key(|root| root.path.len())
        });
        let mut steps = vec![("All locations".to_owned(), None)];
        if let (Some(folder), Some(location)) = (folder, location) {
            let trail = trail(&location.path, folder);
            steps.extend(trail.into_iter().map(|(name, path)| (name, Some(path))));
        }
        let last = steps.len() - 1;
        // The folder above, as Explorer does it.
        if last > 0
            && self.recycle.is_none()
            && ui.input(|input| input.key_pressed(egui::Key::Backspace))
        {
            open = Some(steps[last - 1].1.clone());
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding = egui::vec2(6.0, 4.0);
            for (index, (name, path)) in steps.into_iter().enumerate() {
                if index > 0 {
                    ui.label(RichText::new("›").weak());
                }
                if index == last {
                    ui.label(theme::strong(name));
                } else if ui
                    .add(egui::Button::new(name).frame_when_inactive(false))
                    .clicked()
                {
                    open = Some(path);
                }
            }
        });
        if let Some(folder) = open {
            self.open_space(folder);
        }
    }

    fn render_space_entries(&mut self, ui: &mut egui::Ui) {
        if let Some(issue) = &self.space.issue {
            ui.colored_label(ui.visuals().error_fg_color, issue);
        }
        if let Some(issue) = &self.state.last_action_issue {
            ui.colored_label(ui.visuals().error_fg_color, issue);
        }
        let entries = &self.space.entries;
        let reading = !self.space.waiting.is_empty();
        if entries.is_empty() {
            let text = if reading {
                "Reading…"
            } else {
                "This folder has no indexed files."
            };
            theme::muted(ui, text);
            return;
        }
        let sizes = entries.iter().filter_map(|entry| entry.bytes);
        let total = sizes.fold(0, u64::saturating_add);
        let mut summary = size_text(total);
        if self.space.more {
            let count = count_text(entries.len());
            summary = format!("More than {summary}  ·  the {count} largest items");
        } else if self.space.folder.is_some() && entries.len() > 1 {
            summary = format!("{summary}  ·  {} items", count_text(entries.len()));
        }
        ui.add_space(8.0);
        ui.label(RichText::new(summary).weak());
        ui.add_space(4.0);
        let mut open = None;
        let mut request = None;
        let files = self.file_actions.is_some();
        egui::ScrollArea::vertical()
            .id_salt(("space", &self.space.folder))
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, entries.len(), |ui, rows| {
                for entry in &entries[rows] {
                    let response = render_entry(ui, entry, total, self.space.folder.is_none());
                    let folder = entry.kind == ItemKind::Directory;
                    if folder && response.clicked() {
                        open = Some(entry.path.clone());
                    }
                    if !folder && response.double_clicked() {
                        let action = RowRequest::Action(GuiResultAction::Open);
                        request = Some((entry.path.clone(), action));
                    }
                    response.context_menu(|ui| {
                        let mut chosen = None;
                        // Never offer to recycle a whole location.
                        let menu = RowMenu {
                            files: files && self.space.folder.is_some(),
                            folder,
                            ..Default::default()
                        };
                        row_menu(ui, &menu, &mut chosen);
                        if let Some(chosen) = chosen {
                            request = Some((entry.path.clone(), chosen));
                        }
                    });
                }
            });
        if let Some((path, request)) = request {
            self.run_row_request(ui.ctx(), &path, request);
        }
        if open.is_some() {
            self.open_space(open);
        }
    }
}

/// `location` shows the whole path.
fn render_entry(ui: &mut egui::Ui, entry: &Entry, total: u64, location: bool) -> egui::Response {
    let colors = theme::palette(ui);
    let width = ui.available_width().min(PAGE_WIDTH);
    let size = egui::vec2(width, ROW_HEIGHT - ui.spacing().item_spacing.y);
    let (area, response) = ui.allocate_exact_size(size, egui::Sense::click());
    let folder = entry.kind == ItemKind::Directory;
    let name = if location {
        windows_path(&entry.path)
    } else {
        display_name_from_path(&entry.path)
    };
    let share = entry.bytes.map_or(0.0, |bytes| {
        if total == 0 {
            0.0
        } else {
            (bytes as f64 / total as f64) as f32
        }
    });
    let numbers = entry
        .bytes
        .map_or_else(|| "Counting…".to_owned(), size_text);
    let percent = format!("{:.0}%", share * 100.0);
    let label = format!("{name}, {numbers}, {percent}");
    let response = accessible(response, &label);
    if !ui.is_rect_visible(area) {
        return response;
    }
    let painter = ui.painter();
    painter.rect_filled(area, 6.0, colors.surface);
    let bar = egui::Rect::from_min_size(area.min, egui::vec2(width * share, area.height()));
    painter.rect_filled(bar, 6.0, colors.selection);
    if response.hovered() || response.has_focus() {
        let stroke = egui::Stroke::new(1.0_f32, colors.accent);
        painter.rect_stroke(area, 6.0, stroke, egui::StrokeKind::Inside);
    }
    let builder = egui::UiBuilder::new()
        .max_rect(area.shrink2(egui::vec2(8.0, 0.0)))
        .layout(Layout::left_to_right(Align::Center));
    ui.scope_builder(builder, |ui| {
        let plain = |text: RichText| egui::Label::new(text).selectable(false);
        let (glyph, color) = if location && without_end(&entry.path).ends_with(':') {
            (icon::DRIVE, colors.accent)
        } else {
            theme::file_icon(ui, &name, folder)
        };
        theme::paint_icon(ui, glyph, 16.0, color);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Fixed widths keep the numbers in columns.
            for (text, width) in [(percent, 44.0), (numbers, 80.0)] {
                let size = egui::vec2(width, area.height());
                let layout = Layout::right_to_left(Align::Center);
                ui.allocate_ui_with_layout(size, layout, |ui| {
                    ui.set_min_size(size);
                    ui.add(plain(RichText::new(text).color(colors.text)));
                });
            }
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.add(plain(RichText::new(&name).color(colors.text)).truncate());
            });
        });
    });
    if folder {
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        response
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffinder_core_model::ItemId;
    use ffinder_query_engine::SearchResultRow;

    #[test]
    fn the_trail_leads_from_the_location_to_the_folder() {
        let names = |location, folder| {
            let trail = trail(location, folder).into_iter();
            trail
                .map(|(name, path)| name + "=" + &path)
                .collect::<Vec<_>>()
        };
        assert_eq!(names("C:/", "C:/"), ["C:\\=C:/"]);
        assert_eq!(
            names("C:/", "C:/Users/Sam"),
            ["C:\\=C:/", "Users=C:/Users", "Sam=C:/Users/Sam"]
        );
        assert_eq!(
            names("D:/Photos", "D:/Photos/2026"),
            ["D:\\Photos=D:/Photos", "2026=D:/Photos/2026"]
        );
        assert!(is_inside("c:/users", "C:/"));
        assert!(is_inside("D:/Photos", "D:/photos/"));
        assert!(!is_inside("D:/Photos 2", "D:/Photos"));
    }

    fn reply(rows: &[(&str, u64)]) -> ServiceReply {
        let rows = rows.iter().map(|(path, bytes)| {
            SearchResultRow::new(ItemId::new(1), *path).with_metadata(ItemKind::File, *bytes, 1)
        });
        Ok(IpcResponse::Search {
            generation: SnapshotGeneration::new(1),
            rows: rows.collect(),
            next_offset: None,
            corrected: None,
        })
    }

    #[test]
    fn a_late_answer_for_another_folder_is_ignored() {
        let mut space = Space {
            folder: Some("C:/b".into()),
            waiting: ["C:/b".to_owned()].into(),
            ..Default::default()
        };
        space.receive("in:\"C:/a\"", reply(&[("C:/a/1", 1)]));
        assert!(space.entries.is_empty() && space.waiting.len() == 1);
        space.receive("in:\"C:/b\"", reply(&[("C:/b/1", 5), ("C:/b/2", 2)]));
        assert_eq!(space.entries.len(), 2);
        assert!(space.waiting.is_empty());
    }

    #[test]
    fn locations_show_their_total_and_the_largest_first() {
        let location = |path: &str| Entry {
            path: path.into(),
            kind: ItemKind::Directory,
            bytes: None,
        };
        let mut space = Space {
            entries: vec![location("C:/"), location("D:/")],
            waiting: ["C:/".to_owned(), "D:/".to_owned()].into(),
            ..Default::default()
        };
        space.receive("in:\"C:/\"", reply(&[("C:/1", 5)]));
        space.receive("in:\"D:/\"", reply(&[("D:/1", 5), ("D:/2", 2)]));
        let shown: Vec<_> = space
            .entries
            .iter()
            .map(|entry| (entry.path.as_str(), entry.bytes))
            .collect();
        assert_eq!(shown, [("D:/", Some(7)), ("C:/", Some(5))]);
    }
}
