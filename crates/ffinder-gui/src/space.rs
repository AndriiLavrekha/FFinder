//! Shows what fills a drive: the largest contents of one folder as bars, or
//! everything inside as a map.
use super::search_view::{RowMenu, RowRequest, count_text, row_menu};
use super::space_map::{Action, Item, SpaceMap, click_action};
use super::theme::{self, icon};
use super::*;
use egui::{Align, Layout, RichText};
use ffinder_core_model::ItemKind;

const ROW_HEIGHT: f32 = 40.0;
const BAR_HEIGHT: f32 = 7.0;
const PAGE_WIDTH: f32 = 960.0;
/// Places to show again without reading them.
const MAX_KEPT: usize = 8;
/// The index needs a moment to notice recycled files.
const RELOAD_DELAY: std::time::Duration = std::time::Duration::from_secs(3);
const LIVE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(15);

fn review_searches(today: chrono::NaiveDate) -> [(&'static str, String); 3] {
    let before = |days| {
        today
            .checked_sub_days(chrono::Days::new(days))
            .unwrap_or(today)
    };
    [
        (
            "Old installers",
            format!("type:file ext:msi,msix,appx,msu modified:<{}", before(90)),
        ),
        (
            "Older downloads",
            format!("type:file path:Downloads modified:<{}", before(90)),
        ),
        (
            "Large temporary files",
            "type:file ext:tmp,temp size:>=100MB".into(),
        ),
    ]
}

fn local_drives<'a>(paths: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut drives: Vec<_> = paths
        .into_iter()
        .filter_map(|path| {
            let [letter, b':', b'/' | b'\\', ..] = path.as_bytes() else {
                return None;
            };
            letter
                .is_ascii_alphabetic()
                .then(|| format!("{}:/", char::from(letter.to_ascii_uppercase())))
        })
        .collect();
    drives.sort();
    drives.dedup();
    drives
}

type DriveSizes = Vec<(String, Option<u64>)>;

/// One worker at a time, even if a mapped drive is slow to answer.
#[derive(Default)]
pub(super) struct Capacity {
    free: DriveSizes,
    reading: Option<std::sync::mpsc::Receiver<DriveSizes>>,
    checked: Option<std::time::Instant>,
}

impl Capacity {
    fn update(&mut self, ctx: &egui::Context, roots: &[FolderRootStatus]) {
        if let Some(reading) = &self.reading {
            match reading.try_recv() {
                Ok(free) => self.free = free,
                Err(std::sync::mpsc::TryRecvError::Empty) => return,
                Err(_) => self.free.clear(),
            }
            self.reading = None;
        }
        let drives = local_drives(
            roots
                .iter()
                .filter(|root| root.freshness != FolderRootFreshness::Offline)
                .map(|root| root.path.as_str()),
        );
        if drives.is_empty() {
            self.free.clear();
            return;
        }
        if self.checked.is_some_and(|at| at.elapsed() < LIVE_INTERVAL)
            && self.free.iter().map(|(name, _)| name).eq(&drives)
        {
            return;
        }
        self.checked = Some(std::time::Instant::now());
        let (sender, receiver) = std::sync::mpsc::channel();
        self.reading = Some(receiver);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let free = drives
                .into_iter()
                .map(|drive| {
                    let available = fs2::available_space(windows_path(&drive)).ok();
                    (drive, available)
                })
                .collect();
            let _ = sender.send(free);
            ctx.request_repaint();
        });
    }
}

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
    /// Read only when the map is chosen.
    map: Option<SpaceMap>,
    /// Shown while the same place is read again.
    earlier_map: bool,
    /// The file in the list that was clicked last.
    clicked: Option<String>,
    pub reload_at: Option<std::time::Instant>,
    /// When everything was listed.
    read_at: Option<chrono::DateTime<chrono::Local>>,
    /// A location was still being scanned then.
    unfinished: bool,
    /// Global generation when the initial folder request was dispatched.
    generation: Option<SnapshotGeneration>,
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
    let normalize = |path: &str| {
        let slashed = path.replace('\\', "/");
        let stripped = if let Some(rest) = slashed.strip_prefix("//?/UNC/") {
            format!("//{rest}")
        } else if let Some(rest) = slashed.strip_prefix("//?/") {
            rest.to_owned()
        } else {
            slashed
        };
        fold_name(&stripped)
    };
    let (folder, location) = (normalize(folder), normalize(location));
    let location = without_end(&location);
    without_end(&folder)
        .strip_prefix(location)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '\\']))
}

pub(super) fn incomplete(root: &FolderRootStatus) -> bool {
    let mut parts = root.detail.as_deref().unwrap_or_default().split(" | ");
    let complete = match root.freshness {
        FolderRootFreshness::Offline => false,
        FolderRootFreshness::Fresh => true,
        FolderRootFreshness::Stale => matches!(
            parts.next(),
            Some(
                "reconciliation completed; stale until watcher baseline is active"
                    | "recursive scan completed; stale until reconciliation"
            )
        ),
    };
    !complete || parts.any(|part| !part.is_empty() && !part.starts_with("last complete scan "))
}

impl Space {
    fn affected(&self, paths: &[String]) -> bool {
        self.folder.as_ref().is_none_or(|folder| {
            paths
                .iter()
                .any(|path| is_inside(path, folder) || is_inside(folder, path))
        })
    }

    /// Whether this can be shown again without reading it.
    fn is_recent(&self, now: chrono::DateTime<chrono::Local>) -> bool {
        let minutes = if self.unfinished { 1 } else { 60 };
        let recent = |read_at| now - read_at < chrono::TimeDelta::minutes(minutes);
        // What was interrupted goes on from there.
        self.issue.is_none() && self.read_at.map_or(!self.waiting.is_empty(), recent)
    }

    /// Takes a part of the map. Returns the answer if it is for something else.
    fn receive_map(
        &mut self,
        request: &SearchRequest,
        response: ServiceReply,
    ) -> Option<ServiceReply> {
        if !request.query.starts_with("within:") {
            return Some(response);
        }
        let map = self.map.as_mut()?;
        // Not the answer to an earlier map.
        if map.request() != Some((request.query.clone(), request.page.offset)) {
            return None;
        }
        if let Ok(IpcResponse::Search {
            rows, next_offset, ..
        }) = response
        {
            let items = rows.iter().filter_map(|row| {
                let metadata = row.metadata()?;
                Some(Item {
                    path: row.path().to_owned(),
                    bytes: metadata.size_bytes,
                    is_folder: metadata.kind == ItemKind::Directory,
                })
            });
            map.receive(items.collect(), next_offset);
        } else {
            map.stop();
            self.issue = Some("The map is not complete. Refresh to try again.".into());
        }
        None
    }

    /// Starts the map once the sizes of its largest parts are known.
    fn prepare_map(&mut self) {
        let done = self.map.is_some() && !self.earlier_map;
        if done || !self.waiting.is_empty() || self.entries.is_empty() {
            return;
        }
        let item = |path: &str, bytes| Item {
            path: path.to_owned(),
            bytes,
            is_folder: true,
        };
        let bytes = self.entries.iter().map(|entry| entry.bytes.unwrap_or(0));
        let map = SpaceMap::new(match &self.folder {
            Some(folder) => vec![item(folder, bytes.fold(0, u64::saturating_add))],
            None => {
                let entries = self.entries.iter().zip(bytes);
                entries
                    .map(|(entry, bytes)| item(&entry.path, bytes))
                    .collect()
            }
        });
        self.earlier_map = false;
        self.map = Some(match self.map.take() {
            Some(earlier) => map.after(earlier),
            None => map,
        });
    }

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
            self.more |= more;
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
        if self.waiting.is_empty() && self.issue.is_none() {
            self.read_at = Some(chrono::Local::now());
        }
    }
}

impl FFinderGuiApp {
    /// Opens the page for a folder, or for all locations. What was read
    /// recently is shown as it was, because reading takes work.
    pub(super) fn open_space(&mut self, folder: Option<String>) {
        self.state.panel = GuiPanel::Space;
        if self.space.folder != folder {
            let kept = self.kept_spaces.iter();
            let found = kept.rev().position(|space| space.folder == folder);
            let next = found.map(|at| {
                let at = self.kept_spaces.len() - 1 - at;
                self.kept_spaces.remove(at)
            });
            let Some(next) = next else {
                self.keep_space();
                self.read_space(folder);
                return;
            };
            self.keep_space();
            self.space = next;
        }
        let mut shown: Vec<_> = self.space.entries.iter().map(|it| &it.path).collect();
        let mut locations: Vec<_> = self.state.folder_roots.iter().map(|it| &it.path).collect();
        shown.sort();
        locations.sort();
        let current = self.space.folder.is_some() || shown == locations;
        if !current || !self.space.is_recent(chrono::Local::now()) || self.space_changed() {
            self.read_space(folder);
        }
    }

    fn keep_space(&mut self) {
        let space = std::mem::take(&mut self.space);
        if space.is_recent(chrono::Local::now()) {
            self.kept_spaces.push(space);
        }
        if self.kept_spaces.len() > MAX_KEPT {
            self.kept_spaces.remove(0);
        }
    }

    /// Reads a folder, or all locations, from the index.
    fn read_space(&mut self, folder: Option<String>) {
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
        let map = self.space.map.take().filter(|_| same);
        let clicked = self.space.clicked.take().filter(|_| same);
        let unfinished = self.state.folder_roots.iter().any(|root| {
            folder
                .as_ref()
                .is_none_or(|path| is_inside(path, &root.path))
                && incomplete(root)
        });
        self.space = Space {
            more: same && folder.is_some() && self.space.more,
            generation: self
                .state
                .status
                .as_ref()
                .and_then(|status| status.generation),
            clicked,
            folder,
            unfinished,
            earlier_map: map.is_some(),
            map,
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
        } else if self.state.space_map && self.state.panel == GuiPanel::Space {
            self.space.prepare_map();
            let Some((query, offset)) = self.space.map.as_ref().and_then(SpaceMap::request) else {
                return;
            };
            self.details_pending = self.details.submit(IpcRequest::Search(SearchRequest {
                query,
                page: PageSpec {
                    offset,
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
            } else if let Some(response) = self.space.receive_map(&request, response) {
                self.space.receive(&request.query, response);
            }
        }
        if self.state.panel != GuiPanel::Space {
            return;
        }
        if !self.hud_hidden && self.duplicates.is_none() {
            self.capacity.update(ctx, &self.state.folder_roots);
            if !self.control_pending
                && let Some(last) = self.last_refresh_attempt
            {
                let due = LIVE_INTERVAL.saturating_sub(last.elapsed());
                if due.is_zero() {
                    self.refresh_status();
                    ctx.request_repaint();
                } else {
                    ctx.request_repaint_after(due);
                }
            }
            let reading_map =
                self.state.space_map && self.space.map.as_ref().is_some_and(SpaceMap::is_reading);
            if !self.details_pending
                && self.space.waiting.is_empty()
                && !reading_map
                && self.space_changed()
            {
                self.read_space(self.space.folder.clone());
            }
        }
        self.read_next_folder();
        if self.details_pending {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        if let Some(due) = self.space.reload_at {
            let remaining = due.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                self.read_space(self.space.folder.clone());
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
    }

    fn space_changed(&self) -> bool {
        let current = self
            .state
            .status
            .as_ref()
            .and_then(|status| status.generation);
        current.is_some() && self.space.generation != current
    }

    pub(super) fn reload_affected_spaces(&mut self, paths: &[String]) {
        if paths.is_empty() {
            self.reload_space_soon();
            return;
        }
        self.kept_spaces.retain(|space| !space.affected(paths));
        if self.space.affected(paths) {
            self.space.reload_at = Some(std::time::Instant::now() + RELOAD_DELAY);
        }
    }

    pub(super) fn reload_space_soon(&mut self) {
        self.kept_spaces.clear();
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
                if let Some(trends) = &mut self.trends {
                    ui.collapsing("Where did my disk space go?", |ui| trends.growth(ui));
                }
                self.render_space_entries(ui);
            });
    }

    fn render_space_header(&mut self, ui: &mut egui::Ui) {
        let mut open = None;
        let mut read = false;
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
                    read = true;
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
        if read {
            self.capacity.checked = None;
            self.read_space(self.space.folder.clone());
        } else if let Some(folder) = open {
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
        ui.horizontal_wrapped(|ui| {
            ui.menu_button("Review files", |ui| {
                ui.weak("Search all indexed locations. Review files before removing any.");
                for (name, query) in review_searches(chrono::Local::now().date_naive()) {
                    if ui.button(name).on_hover_text(&query).clicked() {
                        self.state.set_search_text(query);
                        self.open_panel(GuiPanel::Search);
                        self.submit_search(0);
                        ui.close();
                    }
                }
            });
            if ui.button("Cleanup suggestions…").clicked() {
                let root = self.space.folder.clone();
                self.open_cleanup(root);
            }
            if ui.button("Similar photos…").clicked() {
                let root = self.space.folder.clone();
                self.open_similar(root);
            }
            for (drive, bytes) in &self.capacity.free {
                if self
                    .space
                    .folder
                    .as_ref()
                    .is_none_or(|path| is_inside(path, drive))
                {
                    let size = bytes.map_or_else(|| "unavailable".into(), size_text);
                    ui.weak(format!("{} free {size}", without_end(drive)));
                }
            }
            if self.space.unfinished {
                ui.weak("Partial index coverage");
            }
        });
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
            summary = format!("More than {summary}");
            if self.space.folder.is_some() {
                let count = count_text(entries.len());
                summary += &format!("  ·  the {count} largest items");
            }
        } else if self.space.folder.is_some() && entries.len() > 1 {
            summary = format!("{summary}  ·  {} items", count_text(entries.len()));
        }
        let map = self.space.map.as_ref();
        let reading_map = self.space.earlier_map || map.is_none_or(SpaceMap::is_reading);
        if reading || self.state.space_map && reading_map {
            summary += "  ·  Reading…";
        } else if let Some(read_at) = self.space.read_at {
            summary += &format!("  ·  Read at {}", read_at.format("%H:%M"));
        }
        ui.add_space(8.0);
        let mut show_map = self.state.space_map;
        ui.horizontal(|ui| {
            ui.selectable_value(&mut show_map, false, "Bars");
            ui.selectable_value(&mut show_map, true, "Map");
            ui.add(egui::Label::new(RichText::new(summary).weak()).truncate());
        });
        ui.add_space(4.0);
        if show_map != self.state.space_map {
            self.state.space_map = show_map;
            self.state.persist_gui_preferences();
        }
        if show_map {
            self.render_space_map(ui);
            return;
        }
        let entries = &self.space.entries;
        let mut open = None;
        let mut request = None;
        let clicked = &mut self.space.clicked;
        let largest = entries.iter().filter_map(|entry| entry.bytes).max();
        let largest = largest.unwrap_or(0);
        let files = self.file_actions.is_some();
        egui::ScrollArea::vertical()
            .id_salt(("space", &self.space.folder))
            .auto_shrink([false, false])
            .show_rows(ui, ROW_HEIGHT, entries.len(), |ui, rows| {
                for entry in &entries[rows] {
                    let response =
                        render_entry(ui, entry, (total, largest), self.space.folder.is_none());
                    let folder = entry.kind == ItemKind::Directory;
                    match click_action(&response, &entry.path, folder, clicked.as_deref()) {
                        Some(Action::Enter(path)) => open = Some(path),
                        Some(Action::Open(path)) => {
                            let action = RowRequest::Action(GuiResultAction::Open);
                            request = Some((path, action));
                        }
                        None => {}
                    }
                    if response.clicked() {
                        *clicked = Some(entry.path.clone());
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

impl FFinderGuiApp {
    fn render_space_map(&mut self, ui: &mut egui::Ui) {
        let Some(map) = &mut self.space.map else {
            return;
        };
        let (response, action) = map.render(ui);
        let mut request = None;
        if let Some(target) = map.menu.clone() {
            // Never offer to recycle a whole location.
            let mut roots = self.state.folder_roots.iter();
            let location = roots.any(|root| is_inside(&root.path, &target.path));
            let menu = RowMenu {
                files: self.file_actions.is_some() && !location,
                folder: target.is_folder,
                ..Default::default()
            };
            response.context_menu(|ui| row_menu(ui, &menu, &mut request));
            if let Some(request) = request {
                self.run_row_request(ui.ctx(), &target.path, request);
            }
        }
        match action {
            Some(Action::Enter(folder)) => self.open_space(Some(folder)),
            Some(Action::Open(path)) => {
                let open = RowRequest::Action(GuiResultAction::Open);
                self.run_row_request(ui.ctx(), &path, open);
            }
            None => {}
        }
    }
}

/// `location` shows the whole path.
fn render_entry(
    ui: &mut egui::Ui,
    entry: &Entry,
    (total, largest): (u64, u64),
    location: bool,
) -> egui::Response {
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
    // Below the text, which stays readable next to a bright color.
    let mut bar = area;
    bar.min.y = bar.max.y - BAR_HEIGHT;
    bar.set_width(width * share);
    let color = theme::by_size(
        colors.surface,
        theme::vivid(ui).large,
        entry.bytes.unwrap_or(0),
        largest,
    );
    painter.rect_filled(bar, 3.0, color);
    if response.hovered() || response.has_focus() {
        let stroke = egui::Stroke::new(1.0_f32, colors.accent);
        painter.rect_stroke(area, 6.0, stroke, egui::StrokeKind::Inside);
    }
    let builder = egui::UiBuilder::new()
        .max_rect(egui::Rect::from_min_max(
            area.min + egui::vec2(8.0, 0.0),
            area.max - egui::vec2(8.0, BAR_HEIGHT),
        ))
        .layout(Layout::left_to_right(Align::Center));
    // The row keeps its own height, whatever the text needs.
    let ui = &mut ui.new_child(builder);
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
            let size = egui::vec2(width, area.height() - BAR_HEIGHT);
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
    fn completed_scan_timestamp_is_not_a_coverage_warning() {
        let base = "reconciliation completed; stale until watcher baseline is active";
        let timestamp = " | last complete scan 2026-12-26 16:00:00 UTC, 12 entries in 1ms";
        let status = |extra: &str| {
            FolderRootStatus::stale("root", "C:/", format!("{base}{extra}{timestamp}"))
        };
        assert!(!incomplete(&status("")));
        for warning in [
            " | scanning",
            " | scan queued",
            " | Indexing paused. Results may be out of date.",
            " | Cache recovery failed.",
        ] {
            assert!(incomplete(&status(warning)));
        }
        assert!(incomplete(&FolderRootStatus::offline("root", "C:/", base)));
        let mut fresh = FolderRootStatus::fresh("root", "C:/");
        assert!(!incomplete(&fresh));
        fresh.detail = Some("last complete scan 2026-12-26 16:00:00 UTC".into());
        assert!(!incomplete(&fresh));
        fresh.detail = Some("Cache recovery failed.".into());
        assert!(incomplete(&fresh));
    }

    #[test]
    fn recycling_invalidates_only_intersecting_scopes_in_either_path_style() {
        let client = StartupErrorClient {
            error: GuiServiceError::service_unavailable("test"),
        };
        let mut app = FFinderGuiApp::with_state(client, FFinderGuiState::new());
        app.kept_spaces = ["C:/a/b", "C:/a/b/child", "C:/a/bb", "D:/a"]
            .map(|folder| Space {
                folder: Some(folder.to_owned()),
                ..Default::default()
            })
            .into();
        app.reload_affected_spaces(&["c:\\a\\b\\child".into()]);
        assert!(app.space.reload_at.is_some());
        assert_eq!(app.kept_spaces.len(), 2);
        assert_eq!(app.kept_spaces[0].folder.as_deref(), Some("C:/a/bb"));
    }

    #[test]
    fn review_shortcuts_make_ordinary_editable_file_searches() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 26).unwrap();
        let reviews = review_searches(today);
        for (_, query) in &reviews {
            ffinder_query_engine::parse_query(query).unwrap();
            assert!(query.contains("type:file"));
        }
        assert!(reviews[0].1.contains("ext:msi"));
        assert!(reviews[0].1.contains("modified:<2026-09-27"));
        assert!(reviews[1].1.contains("path:Downloads"));
        assert!(reviews[2].1.contains("size:>=100MB"));
    }

    #[test]
    fn disk_free_space_is_checked_once_per_drive_and_skips_remote_names() {
        assert_eq!(
            local_drives(["D:/", "d:/nested", "C:\\Here", "//remote/share", "relative"]),
            ["C:/", "D:/"]
        );
    }

    #[test]
    fn generation_refresh_preserves_the_list_and_navigation_rejects_late_answers() {
        let client = StartupErrorClient {
            error: GuiServiceError::service_unavailable("test"),
        };
        let mut app = FFinderGuiApp::with_state(client, FFinderGuiState::new());
        app.state.folder_roots = vec![FolderRootStatus::fresh("c", "C:/")];
        app.state.status = Some(GuiStatus {
            health: ServiceHealth::Ready,
            generation: Some(SnapshotGeneration::new(1)),
            client_sid: "test".into(),
        });
        let (jobs, _asked) = std::sync::mpsc::sync_channel(4);
        app.details.requests = jobs;
        let (answers, replies) = std::sync::mpsc::channel();
        app.details.replies = replies;
        let ctx = egui::Context::default();
        app.open_space(Some("C:/a".into()));
        let request = _asked.try_recv().unwrap().request;
        answers.send((request, reply(&[("C:/a/one", 5)]))).unwrap();
        app.drive_space(&ctx);
        app.state.status.as_mut().unwrap().generation = Some(SnapshotGeneration::new(2));
        app.drive_space(&ctx);
        let refresh = _asked.try_recv().unwrap().request;
        assert_eq!(app.space.entries[0].path, "C:/a/one");
        app.open_space(Some("C:/b".into()));
        answers.send((refresh, reply(&[("C:/a/two", 4)]))).unwrap();
        app.drive_space(&ctx);
        assert_eq!(app.space.folder.as_deref(), Some("C:/b"));
        assert!(app.space.entries.is_empty());
        assert_eq!(app.kept_spaces.len(), 1);
    }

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
    fn the_chosen_view_is_remembered_and_bars_leave_no_trace() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("profile.ffprofile");
        let mut state = FFinderGuiState::new();
        state.set_profile_path(path.to_str().unwrap());
        for map in [true, false] {
            state.space_map = map;
            state.panel = GuiPanel::Space;
            state.persist_gui_preferences();
            assert_eq!(state.panel, GuiPanel::Space);
            state.remember_opened(&["C:/a.txt".into()]);
            assert_eq!(state.panel, GuiPanel::Space);
            let mut loaded = FFinderGuiState::new();
            loaded.set_profile_path(path.to_str().unwrap());
            loaded.load_profile();
            assert_eq!(loaded.space_map, map);
            // Older versions reject keys they do not know.
            let text = std::fs::read_to_string(&path).unwrap();
            assert_eq!(text.contains("gui_space"), map);
        }
    }

    #[test]
    fn the_map_starts_after_the_sizes_and_ignores_late_answers() {
        let mut space = Space {
            folder: Some("C:/b".into()),
            waiting: ["C:/b".to_owned()].into(),
            ..Default::default()
        };
        space.prepare_map();
        assert!(space.map.is_none());
        space.receive("in:\"C:/b\"", reply(&[("C:/b/1", 5)]));
        space.prepare_map();
        let ask = |query: &str| SearchRequest {
            query: query.into(),
            page: PageSpec {
                offset: 0,
                limit: 9,
            },
            cancellation_id: None,
            sort: None,
            preferred: Vec::new(),
        };
        let late = ask("within:\"C:/a\" type:folder size:>=1");
        assert!(space.receive_map(&late, reply(&[])).is_none());
        assert!(space.map.as_ref().unwrap().is_reading());
        for kind in ["folder", "file"] {
            let current = ask(&format!("within:\"C:/b\" type:{kind} size:>=1"));
            assert!(space.map.as_ref().unwrap().is_reading());
            let answer = reply(&[("C:/b/1", 5)]);
            assert!(space.receive_map(&current, answer).is_none());
        }
        assert!(!space.map.as_ref().unwrap().is_reading());
        assert!(space.receive_map(&ask("in:\"C:/b\""), reply(&[])).is_some());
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

    #[test]
    fn what_was_read_is_shown_again_for_a_while() {
        let now = chrono::Local::now();
        let ago = |minutes| Some(now - chrono::TimeDelta::minutes(minutes));
        let space = |read_at, unfinished| Space {
            read_at,
            unfinished,
            ..Default::default()
        };
        assert!(!space(None, false).is_recent(now));
        assert!(space(ago(59), false).is_recent(now));
        assert!(!space(ago(61), false).is_recent(now));
        assert!(!space(ago(2), true).is_recent(now));
        let mut failed = space(ago(1), false);
        failed.issue = Some("The map is not complete.".into());
        assert!(!failed.is_recent(now));
    }

    #[test]
    fn every_row_has_the_height_that_scrolling_expects() {
        let entry = Entry {
            path: "C:/a".into(),
            kind: ItemKind::Directory,
            bytes: Some(5),
        };
        let mut tops = Vec::new();
        let _ = egui::Context::default().run(egui::RawInput::default(), |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                tops = [0, 1]
                    .map(|_| render_entry(ui, &entry, (5, 5), false).rect.top())
                    .into();
            });
        });
        assert_eq!(tops[1] - tops[0], ROW_HEIGHT);
    }

    #[test]
    fn unlisted_items_of_a_location_are_mentioned() {
        let mut space = Space {
            waiting: ["C:/".to_owned()].into(),
            ..Default::default()
        };
        let mut answer = reply(&[("C:/1", 5)]);
        if let Ok(IpcResponse::Search { next_offset, .. }) = &mut answer {
            *next_offset = Some(1);
        }
        space.receive("in:\"C:/\"", answer);
        assert!(space.more);
    }
}
