//! The search screen: search box, type filters, results and status bar.
use super::theme::{self, icon};
use super::*;
use egui::{Align, Layout, RichText};

/// Ask for more rows this long before the end, so scrolling rarely waits.
const PREFETCH_ROWS: usize = 30;
const ROW_HEIGHT: f32 = 36.0;
const COMPACT_ROW_HEIGHT: f32 = 52.0;

/// Buttons under the search box and the query term behind each.
const TYPE_FILTERS: [(&str, &str); 9] = [
    ("All", ""),
    ("Folders", "type:folder"),
    ("Documents", "type:document"),
    ("Pictures", "type:picture"),
    ("Videos", "type:video"),
    ("Audio", "type:audio"),
    ("Archives", "type:archive"),
    ("Apps", "type:app"),
    ("Code", "type:code"),
];

/// Everyday words, and the filter that a person may mean by them.
const PLAIN_WORDS: [(&str, &str, &str); 12] = [
    ("today", "Changed today", "modified:today"),
    ("yesterday", "Changed yesterday", "modified:yesterday"),
    ("last week", "Changed in the last 7 days", "modified:week"),
    ("this week", "Changed in the last 7 days", "modified:week"),
    (
        "last month",
        "Changed in the last 30 days",
        "modified:month",
    ),
    (
        "this month",
        "Changed in the last 30 days",
        "modified:month",
    ),
    ("last year", "Changed in the last 365 days", "modified:year"),
    ("this year", "Changed in the last 365 days", "modified:year"),
    ("big", "Larger than 100 MB", "size:big"),
    ("large", "Larger than 100 MB", "size:big"),
    ("huge", "Larger than 1 GB", "size:huge"),
    ("empty", "Empty", "size:empty"),
];

const EXAMPLES: [(&str, &str); 10] = [
    ("report 2026", "Both words, in the name or folder"),
    ("\"annual report\"", "Exactly this text"),
    ("report -draft", "Leave out a word"),
    ("ext:pdf,docx", "Only these file types"),
    ("type:folder", "Only folders"),
    ("size:big", "Larger than 100 MB. Also huge or empty"),
    ("size:>20MB", "Larger than any size"),
    (
        "modified:week",
        "Changed in the last 7 days. Also today or month",
    ),
    ("modified:>=2026-01-01", "Changed since a date"),
    ("path:projects", "Inside folders with this name"),
];

const SHORTCUTS: [(&str, &str); 10] = [
    ("Ctrl+K", "Find an action in Tools"),
    ("Enter", "Search box: go to the best match"),
    ("Up, Down", "Choose a result"),
    ("Shift or Ctrl", "Hold and click to choose several"),
    ("Enter", "Open the chosen result"),
    ("Ctrl+Enter", "Show it in its folder"),
    ("Ctrl+C", "Copy the chosen files, to paste them elsewhere"),
    ("Ctrl+Shift+C", "Copy their paths as text"),
    ("Delete", "Move them to the Recycle Bin, after a question"),
    ("Esc", "Back to the search box, then clear it"),
];

fn active_filter(query: &str) -> &'static str {
    candidates::token_active_filter(query, &TYPE_FILTERS)
}

/// Replaces the type filter and keeps the rest of the query. The filter comes
/// first, so typing continues with the words. Preserves quoted phrases and
/// local clauses byte-for-byte.
fn with_filter(query: &str, term: &str) -> String {
    candidates::token_with_filter(query, term, &TYPE_FILTERS)
}

#[cfg(test)]
pub(super) fn test_active_filter(query: &str) -> &'static str {
    active_filter(query)
}

#[cfg(test)]
pub(super) fn test_with_filter(query: &str, term: &str) -> String {
    with_filter(query, term)
}

/// Filters that the words of a query may stand for, each with the query that
/// uses it. The words can also be part of a name, so the user decides.
fn suggested_filters(query: &str) -> Vec<(&'static str, String)> {
    let words: Vec<&str> = query.split_whitespace().collect();
    if query.contains('"') || candidates::query_has_local_clause(query) {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (plain, label, term) in PLAIN_WORDS {
        let plain: Vec<&str> = plain.split(' ').collect();
        let same = |part: &[&str]| {
            let mut pairs = part.iter().zip(&plain);
            pairs.all(|(word, plain)| word.eq_ignore_ascii_case(plain))
        };
        if let Some(at) = words.windows(plain.len()).position(same) {
            let mut words = words.clone();
            words.splice(at..at + plain.len(), [term]);
            found.push((label, words.join(" ") + " "));
        }
    }
    found
}

/// Words of the query that can appear in a name or path.
fn highlight_terms(query: &str) -> Vec<Vec<char>> {
    query
        .split_whitespace()
        .filter(|word| !word.starts_with('-') && !word.contains(':'))
        .map(|word| word.trim_matches('"'))
        .filter(|word| !word.is_empty())
        .map(|word| word.chars().map(folded).collect())
        .collect()
}

/// Lower case, with both separators treated alike, one character for one.
fn folded(letter: char) -> char {
    if letter == '\\' {
        return '/';
    }
    letter.to_lowercase().next().unwrap_or(letter)
}

fn highlighted(
    text: &str,
    terms: &[Vec<char>],
    font: egui::FontId,
    color: egui::Color32,
    match_color: egui::Color32,
) -> egui::text::LayoutJob {
    let letters: Vec<char> = text.chars().map(folded).collect();
    let mut marked = vec![false; letters.len()];
    for term in terms {
        for (start, window) in letters.windows(term.len()).enumerate() {
            if window == term {
                marked[start..start + term.len()].fill(true);
            }
        }
    }
    let mut job = egui::text::LayoutJob::default();
    let mut section = String::new();
    for (index, letter) in text.chars().enumerate() {
        section.push(letter);
        if marked.get(index + 1) != Some(&marked[index]) {
            let color = if marked[index] { match_color } else { color };
            let format = egui::TextFormat::simple(font.clone(), color);
            job.append(&std::mem::take(&mut section), 0.0, format);
        }
    }
    job
}

/// The folder of a result, written the way Windows shows it.
fn folder_text(path: &str) -> String {
    let end = path.rfind(['/', '\\']).unwrap_or_default();
    let folder = windows_path(&path[..end]);
    if folder.ends_with(':') {
        folder + "\\"
    } else {
        folder
    }
}

pub(super) fn count_text(count: usize) -> String {
    let digits = count.to_string();
    let mut text = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    text
}

/// What the user asked for in one frame, applied after the rows are drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RowRequest {
    Shelf,
    AddToShelf,
    Changes(ChangeKind),
    Locks,
    Tags,
    Content,
    Compare,
    Archives,
    Convert,
    Pin,
    Action(GuiResultAction),
    Copy,
    CopyName,
    Recycle,
    Preview,
    /// Shows what fills this folder.
    Space,
}

/// What the menu of a row can offer.
#[derive(Default)]
pub(super) struct RowMenu {
    /// Actions on the files themselves are available.
    pub files: bool,
    pub folder: bool,
    /// Several rows are selected.
    pub several: bool,
    /// The row is a search result. The shortcuts work only there.
    pub result: bool,
}

pub(super) const ROW_ACTIONS: &[(&str, &str, &str, RowRequest)] = &[
    (icon::FOLDER, "Open shelf", "", RowRequest::Shelf),
    (icon::FOLDER, "Add to shelf", "", RowRequest::AddToShelf),
    (
        icon::FILE,
        "Rename…",
        "F2",
        RowRequest::Changes(ChangeKind::Rename),
    ),
    (
        icon::COPY,
        "Copy to…",
        "",
        RowRequest::Changes(ChangeKind::Copy),
    ),
    (
        icon::FOLDER,
        "Move to…",
        "",
        RowRequest::Changes(ChangeKind::Move),
    ),
    (
        icon::BACK,
        "Undo last rename…",
        "",
        RowRequest::Changes(ChangeKind::Undo),
    ),
    (
        icon::BACK,
        "Review recovery…",
        "",
        RowRequest::Changes(ChangeKind::Finish),
    ),
    (icon::HELP, "What's using this file?", "", RowRequest::Locks),
    (icon::FILE, "Tags…", "", RowRequest::Tags),
    (
        icon::SEARCH,
        "Search file contents…",
        "",
        RowRequest::Content,
    ),
    (icon::COPY, "Compare…", "", RowRequest::Compare),
    (icon::FOLDER, "Inspect archive…", "", RowRequest::Archives),
    (icon::FILE, "Convert images / PDF…", "", RowRequest::Convert),
    (
        icon::OPEN,
        "Open",
        "Enter",
        RowRequest::Action(GuiResultAction::Open),
    ),
    (
        icon::FOLDER,
        "Show in folder",
        "Ctrl+Enter",
        RowRequest::Action(GuiResultAction::OpenContainingFolder),
    ),
    (icon::PREVIEW, "Preview", "Space", RowRequest::Preview),
    ("\u{E718}", "Pin or unpin", "", RowRequest::Pin),
    (icon::COPY, "Copy", "Ctrl+C", RowRequest::Copy),
    (
        icon::COPY,
        "Copy path",
        "Ctrl+Shift+C",
        RowRequest::Action(GuiResultAction::CopyPath),
    ),
    (icon::COPY, "Copy name", "", RowRequest::CopyName),
    (icon::SPACE, "Show what fills it", "", RowRequest::Space),
    (
        icon::RECYCLE,
        "Move to Recycle Bin…",
        "Delete",
        RowRequest::Recycle,
    ),
];

pub(super) fn row_menu(ui: &mut egui::Ui, menu: &RowMenu, request: &mut Option<RowRequest>) {
    ui.set_min_width(240.0);
    for &(glyph, label, shortcut, chosen) in ROW_ACTIONS {
        let offered = match chosen {
            RowRequest::Shelf
            | RowRequest::Changes(ChangeKind::Undo | ChangeKind::Finish | ChangeKind::Restore) => {
                false
            }
            RowRequest::AddToShelf => menu.result && menu.files,
            RowRequest::Changes(ChangeKind::Copy) => menu.result && menu.files,
            RowRequest::Changes(_) => menu.result && menu.files && (!menu.folder || menu.several),
            RowRequest::Locks => menu.result && menu.files && !menu.folder && !menu.several,
            RowRequest::Tags => menu.files,
            RowRequest::Content => menu.files,
            RowRequest::Compare => menu.files,
            RowRequest::Archives => menu.files && !menu.folder,
            RowRequest::Convert => menu.files && !menu.folder,
            RowRequest::Copy | RowRequest::Recycle => menu.files,
            RowRequest::Preview => !menu.folder && !menu.several,
            RowRequest::Space => menu.folder && !menu.several && menu.result,
            RowRequest::Pin => menu.result && !menu.several,
            _ => true,
        };
        if !offered {
            continue;
        }
        let shortcut = if menu.result { shortcut } else { "" };
        let button = egui::Button::new((glyph, label)).shortcut_text(shortcut);
        if accessible(ui.add(button), label).clicked() {
            *request = Some(chosen);
            ui.close();
        }
    }
}

impl FFinderGuiState {
    fn shown_words(&self) -> &str {
        self.corrected.as_deref().unwrap_or(&self.search_text)
    }
}

impl FFinderGuiApp {
    pub(super) fn render_search_screen(&mut self, ctx: &egui::Context) {
        let bar = |ui: &egui::Ui, vertical| {
            egui::Frame::new()
                .fill(ui.visuals().panel_fill)
                .inner_margin(egui::Margin::symmetric(16, vertical))
        };
        let style = egui::Frame::new().fill(ctx.style().visuals.panel_fill);
        let search_box_focused = egui::TopBottomPanel::top("search_header")
            .frame(style)
            .show_separator_line(false)
            .show(ctx, |ui| {
                bar(ui, 12)
                    .show(ui, |ui| {
                        self.render_notices(ui);
                        self.show_tabs(ui);
                        let focused = self.render_search_box(ui);
                        self.render_type_filters(ui);
                        focused
                    })
                    .inner
            })
            .inner;
        egui::TopBottomPanel::bottom("status_bar")
            .frame(style)
            .show(ctx, |ui| {
                bar(ui, 6).show(ui, |ui| self.render_status_bar(ui));
            });
        egui::CentralPanel::default()
            .frame(style.inner_margin(egui::Margin::symmetric(16, 0)))
            .show(ctx, |ui| {
                self.handle_result_keyboard(ui, search_box_focused);
                self.render_result_area(ui);
            });
        self.render_tools(ctx);
    }

    fn render_search_box(&mut self, ui: &mut egui::Ui) -> bool {
        let colors = theme::palette(ui);
        let id = egui::Id::new("search_input");
        // The buttons come first and the box takes the rest. They are wider
        // where Windows has no icon font.
        let size = egui::vec2(ui.available_width(), 44.0);
        let layout = Layout::right_to_left(Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            if theme::show_icon_button(ui, icon::SETTINGS, "Settings").clicked() {
                self.open_panel(GuiPanel::Settings);
            }
            if theme::show_icon_button(ui, icon::SPACE, "What fills my drives").clicked() {
                self.open_space(None);
            }
            self.render_search_help(ui);
            if size.x < 650.0 {
                ui.menu_button("More", |ui| {
                    ui.horizontal(|ui| self.search_tools(ui));
                });
            } else {
                self.search_tools(ui);
            }
            let border = if ui.memory(|memory| memory.has_focus(id)) {
                colors.accent
            } else {
                colors.line
            };
            let width = ui.available_width() - 26.0;
            egui::Frame::new()
                .fill(colors.surface)
                .stroke(egui::Stroke::new(1.0_f32, border))
                .corner_radius(10)
                .inner_margin(egui::Margin::symmetric(12, 4))
                .show(ui, |ui| {
                    let size = egui::vec2(width.max(80.0), 34.0);
                    let layout = Layout::left_to_right(Align::Center);
                    ui.allocate_ui_with_layout(size, layout, |ui| {
                        ui.set_min_size(size);
                        theme::paint_icon(ui, icon::SEARCH, 16.0, colors.muted);
                        self.render_search_input(ui, id)
                    })
                    .inner
                })
                .inner
        })
        .inner
    }

    fn render_search_input(&mut self, ui: &mut egui::Ui, id: egui::Id) -> bool {
        // Space for the button that clears the box.
        let width = (ui.available_width() - 56.0).max(30.0);
        let response = accessible(
            ui.add(
                egui::TextEdit::singleline(&mut self.state.search_text)
                    .id(id)
                    .hint_text("Search files and folders")
                    .font(egui::FontId::proportional(16.0))
                    .frame(false)
                    .vertical_align(Align::Center)
                    .desired_width(width),
            ),
            "Search files and folders",
        );
        if self.tools_open() || self.recycle.is_some() || self.preview.is_some() {
            return false;
        }
        if response.changed() {
            self.query_edited(ui.input(|input| input.time));
        }
        let escape = ui.input(|input| input.key_pressed(egui::Key::Escape));
        let clear = !self.state.search_text.is_empty()
            && (theme::show_icon_button(ui, icon::CLEAR, "Clear search").clicked()
                || escape && response.lost_focus());
        if clear {
            self.replace_query(ui.ctx(), String::new());
        }
        if self.state.take_search_focus_request() || escape {
            response.request_focus();
        }
        if response.has_focus()
            && !self.state.search_results.is_empty()
            && ui.input(|input| {
                input.key_pressed(egui::Key::ArrowDown) || input.key_pressed(egui::Key::ArrowUp)
            })
        {
            response.surrender_focus();
        }
        if std::mem::take(&mut self.select_query) && !self.state.search_text.is_empty() {
            let mut state = egui::text_edit::TextEditState::load(ui.ctx(), id).unwrap_or_default();
            let end = egui::text::CCursor::new(self.state.search_text.chars().count());
            let all = egui::text::CCursorRange::two(egui::text::CCursor::new(0), end);
            state.cursor.set_char_range(Some(all));
            state.store(ui.ctx(), id);
        }
        if response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter)) {
            if self.state.has_query()
                && self.pending_search.is_none()
                && self.state.result_generation.is_some()
            {
                self.select_first_result();
            } else {
                // Skip the delay after typing.
                self.keep_previous_rows();
                self.submit_search_explicit(0);
                self.select_first = true;
            }
        }
        // Enter can submit the query and surrender focus in the same frame.
        response.has_focus() || response.lost_focus()
    }

    /// The text in the box changed. Search again when typing pauses.
    fn query_edited(&mut self, now: f64) {
        self.select_first = false;
        self.set_active_smart_folder(None);
        self.cancel_active_search();
        self.keep_previous_rows();
        self.state.clear_results();
        self.state.search_issue = None;
        if !self.state.search_text.trim().is_empty() {
            self.pending_search = Some((now + LIVE_SEARCH_DELAY.as_secs_f64(), 0));
        }
    }

    /// Changes the query for the user and puts the caret after it.
    pub(super) fn replace_query(&mut self, ctx: &egui::Context, query: String) {
        let id = egui::Id::new("search_input");
        let mut state = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
        let end = egui::text::CCursor::new(query.chars().count());
        let range = egui::text::CCursorRange::one(end);
        state.cursor.set_char_range(Some(range));
        state.store(ctx, id);
        self.state.search_text = query;
        self.state.search_focus_requested = true;
        self.query_edited(ctx.input(|input| input.time));
        ctx.request_repaint();
    }

    /// Without this, the list would vanish for a moment with every letter.
    fn keep_previous_rows(&mut self) {
        if !self.state.search_results.is_empty() {
            self.previous_rows = std::mem::take(&mut self.state.search_results);
        }
    }

    fn render_search_help(&mut self, ui: &mut egui::Ui) {
        let config = egui::containers::menu::MenuConfig::new()
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
        let button = theme::icon_button(ui, icon::HELP, "Search tips");
        let (response, _) = egui::containers::menu::MenuButton::from_button(button)
            .config(config)
            .ui(ui, |ui| {
                ui.set_min_width(380.0);
                ui.label(theme::strong("Search tips"));
                ui.label("Select an example to try it. Combine as many as you like.");
                egui::Grid::new("search_examples")
                    .num_columns(2)
                    .spacing([16.0, 2.0])
                    .show(ui, |ui| {
                        for (query, meaning) in EXAMPLES {
                            if ui.button(RichText::new(query).monospace()).clicked() {
                                self.replace_query(ui.ctx(), query.to_owned());
                                ui.close();
                            }
                            ui.label(RichText::new(meaning).weak());
                            ui.end_row();
                        }
                    });
                ui.separator();
                ui.label(theme::strong("Keyboard"));
                egui::Grid::new("search_shortcuts")
                    .num_columns(2)
                    .spacing([16.0, 2.0])
                    .show(ui, |ui| {
                        if self.shortcut_support == shortcut::Support::Working
                            && let Some(shortcut) = self.state.shortcut
                        {
                            ui.label(shortcut.to_string());
                            ui.label(RichText::new("Open or hide FFinder from any program").weak());
                            ui.end_row();
                        }
                        for (keys, meaning) in SHORTCUTS {
                            ui.label(keys);
                            ui.label(RichText::new(meaning).weak());
                            ui.end_row();
                        }
                    });
            });
        accessible(response.on_hover_text("Search tips"), "Search tips");
    }

    fn render_type_filters(&mut self, ui: &mut egui::Ui) {
        let active = active_filter(&self.state.search_text);
        let colors = theme::palette(ui);
        let columns: Vec<_> = self
            .state
            .result_columns
            .iter()
            .copied()
            .filter(GuiResultColumnPreference::is_visible)
            .collect();
        ui.add_space(2.0);
        let size = egui::vec2(ui.available_width(), 0.0);
        ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Min), |ui| {
            ui.spacing_mut().interact_size.y = 28.0;
            self.render_sort_menu(ui, &columns);
            let label = if self.shelf.len() == 0 {
                "Tools".to_owned()
            } else {
                format!("Tools · {}", self.shelf.len())
            };
            if accessible(
                ui.button(label).on_hover_text("Find an action (Ctrl+K)"),
                "Tools",
            )
            .clicked()
            {
                self.open_palette(ui.ctx());
            }
            let layout = Layout::left_to_right(Align::Min).with_main_wrap(true);
            ui.with_layout(layout, |ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                let padding = if ui.available_width() < 640.0 {
                    8.0
                } else {
                    12.0
                };
                ui.spacing_mut().button_padding = egui::vec2(padding, 4.0);
                ui.spacing_mut().interact_size.y = 28.0;
                for (label, term) in TYPE_FILTERS {
                    let selected = term == active;
                    let text = if selected {
                        RichText::new(label).color(colors.selected_text)
                    } else {
                        RichText::new(label).color(colors.muted)
                    };
                    let button = egui::Button::selectable(selected, text).corner_radius(14);
                    if ui.add(button).clicked() && !selected {
                        let query = with_filter(&self.state.search_text, term);
                        self.replace_query(ui.ctx(), query);
                    }
                }
            });
        });
    }

    fn render_result_area(&mut self, ui: &mut egui::Ui) {
        self.render_hints(ui);
        let error = ui.visuals().error_fg_color;
        if let Some(issue) = &self.state.last_action_issue {
            ui.colored_label(error, issue);
        }
        let waiting = self.state.is_searching
            || self.pending_search.is_some()
            // The list of all files is requested after this frame.
            || self.state.search_text.trim().is_empty()
                && self.state.files.is_none()
                && self.state.search_issue.is_none()
                && self.state.actions_enabled()
                && !self.state.folder_roots.is_empty();
        if !waiting || !self.state.search_results.is_empty() {
            self.previous_rows.clear();
        }
        if !self.state.search_results.is_empty() {
            self.render_results(ui);
        } else if !self.previous_rows.is_empty() {
            // Show the old rows until the new ones arrive, but do not let a
            // click act on them.
            self.state.search_results = std::mem::take(&mut self.previous_rows);
            self.render_results(ui);
            self.previous_rows = std::mem::take(&mut self.state.search_results);
            self.state.selected_result = None;
        } else {
            self.render_empty(ui, waiting);
        }
    }

    /// A corrected typo, or a filter that the words may stand for.
    fn render_hints(&mut self, ui: &mut egui::Ui) {
        if self.render_local_hints(ui) {
            return;
        }
        if let Some(words) = &self.state.corrected {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Nothing matches your words. Showing results for").weak());
                ui.label(theme::strong(words));
            });
        }
        let filters = suggested_filters(&self.state.search_text);
        if !filters.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Use as a filter:").weak());
                for (label, query) in filters {
                    if ui.button(label).clicked() {
                        self.replace_query(ui.ctx(), query);
                    }
                }
            });
        }
    }

    /// Explains why there are no rows and offers the next step.
    fn render_empty(&mut self, ui: &mut egui::Ui, waiting: bool) {
        let no_locations = self.state.folder_roots.is_empty() && self.state.volumes.is_empty();
        let browsing = self.state.search_text.trim().is_empty();
        let mut button = None;
        let (glyph, title, text) = if let Some(issue) = &self.state.search_issue {
            match issue {
                GuiSearchIssue::Cancelled => {
                    button = Some("Search again");
                    (icon::SEARCH, "Search stopped", String::new())
                }
                GuiSearchIssue::InvalidQuery { message } => (
                    icon::HELP,
                    "This search is not complete",
                    format!("{message}\nSearch tips beside the search box shows examples."),
                ),
                other => (
                    icon::HELP,
                    "Search is not available",
                    search_issue_text(other).to_owned(),
                ),
            }
        } else if waiting {
            (icon::SEARCH, "Searching…", String::new())
        } else if !self.state.actions_enabled() {
            return;
        } else if no_locations {
            button = Some("Choose drives and folders");
            (
                icon::FOLDER,
                "Choose what to search",
                "FFinder needs to know which drives or folders to look in.".to_owned(),
            )
        } else if browsing
            && self
                .state
                .files
                .as_ref()
                .is_some_and(|files| files.scanning)
        {
            (
                icon::REFRESH,
                "Reading your files…",
                "They appear here as they are found.".to_owned(),
            )
        } else if browsing {
            (
                icon::FOLDER,
                "No files yet",
                "Open Index status to see how far FFinder is.".to_owned(),
            )
        } else {
            button = Some("Clear search");
            (
                icon::SEARCH,
                "No matches",
                "Try fewer letters or another filter.".to_owned(),
            )
        };
        let muted = theme::palette(ui).muted;
        let mut clicked = false;
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() / 2.0 - 90.0).max(8.0));
                theme::paint_icon(ui, glyph, 36.0, muted);
                ui.heading(title);
                if !text.is_empty() {
                    ui.label(RichText::new(text).weak());
                }
                if let Some(label) = button {
                    ui.add_space(4.0);
                    clicked = ui.add(theme::primary_button(ui, label)).clicked();
                }
            });
        });
        if !clicked {
        } else if no_locations {
            self.setup = Some(setup::Setup::new(true));
            self.open_panel(GuiPanel::Settings);
        } else if self.state.search_issue.is_some() {
            self.submit_search_explicit(0);
        } else {
            self.replace_query(ui.ctx(), String::new());
        }
    }

    fn result_summary(&self) -> String {
        let count = self.state.search_results.len();
        if let Some(files) = &self.state.files {
            return self.state.browser_label(files);
        }
        if self.state.result_generation.is_none() {
            return String::new();
        }
        let position = self
            .state
            .selected_result()
            .map_or_else(String::new, |index| {
                format!("{} of ", count_text(index + 1))
            });
        match (self.state.next_offset.is_some(), count) {
            (true, _) => format!("{position}{}+ matches", count_text(count)),
            (false, 1) => "1 match".to_owned(),
            (false, _) => format!("{position}{} matches", count_text(count)),
        }
    }

    fn render_status_bar(&mut self, ui: &mut egui::Ui) {
        let narrow = ui.available_width() < 700.0;
        ui.spacing_mut().button_padding = egui::vec2(10.0, 4.0);
        ui.spacing_mut().interact_size.y = 28.0;
        ui.horizontal(|ui| {
            // The order changed or a query runs. Quiet updates are not shown.
            let searching = self.state.is_searching && self.state.result_generation.is_none();
            if searching {
                ui.label("Searching…");
                if ui.button("Stop").clicked() {
                    self.cancel_active_search();
                }
            } else {
                let selected = self.state.selected_count();
                if selected > 1 {
                    ui.label(format!("{} selected", count_text(selected)));
                } else {
                    ui.label(self.result_summary());
                }
            }
            if let Some((color, text)) = self.index_summary(ui) {
                ui.add_space(12.0);
                let response = theme::status(ui, color, &text)
                    .interact(egui::Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_text("Open index status");
                if accessible(response, "Open index status").clicked() {
                    self.open_panel(GuiPanel::Diagnostics);
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let selected = self.state.selected_count() > 0;
                for (glyph, label, action, shortcut) in [
                    (
                        icon::COPY,
                        "Copy path",
                        GuiResultAction::CopyPath,
                        "Ctrl+Shift+C",
                    ),
                    (
                        icon::FOLDER,
                        "Show in folder",
                        GuiResultAction::OpenContainingFolder,
                        "Ctrl+Enter",
                    ),
                    (icon::OPEN, "Open", GuiResultAction::Open, "Enter"),
                ] {
                    if theme::action_button(ui, selected, glyph, label, narrow)
                        .on_hover_text(format!("{label} ({shortcut})"))
                        .clicked()
                    {
                        let mut shell = PlatformGuiShell { ctx: ui.ctx() };
                        self.state.activate_selected_result(&mut shell, action);
                    }
                }
            });
        });
    }

    /// One line about the locations. The callout covers a lost connection.
    fn index_summary(&self, ui: &egui::Ui) -> Option<(egui::Color32, String)> {
        if !self.state.actions_enabled() || self.state.folder_roots.is_empty() {
            return None;
        }
        let colors = theme::palette(ui);
        let scanning = self
            .state
            .files
            .as_ref()
            .is_some_and(|files| files.scanning)
            || self.state.folder_roots.iter().any(|root| {
                root.detail
                    .as_deref()
                    .is_some_and(|detail| detail.contains("| scan"))
            });
        let offline = |root: &FolderRootStatus| root.freshness == FolderRootFreshness::Offline;
        let color = if self.state.folder_roots.iter().any(offline) {
            colors.warning
        } else if scanning {
            colors.accent
        } else {
            colors.good
        };
        let mut text = self.state.folder_summary();
        if scanning {
            text.push_str("  ·  Indexing…");
        }
        Some((color, text))
    }

    fn render_results(&mut self, ui: &mut egui::Ui) {
        if let Some(files) = self.state.files.as_mut() {
            files.first_visible = None;
            files.missing = None;
        }
        let columns: Vec<_> = self
            .state
            .result_columns
            .iter()
            .copied()
            .filter(GuiResultColumnPreference::is_visible)
            .collect();
        if columns.is_empty() {
            ui.label("Choose at least one column in Settings.");
            return;
        }
        // Only a pointer over a separator needs a visible line.
        ui.visuals_mut().widgets.noninteractive.bg_stroke = egui::Stroke::NONE;
        ui.spacing_mut().item_spacing.y = 0.0;
        let required = columns
            .iter()
            .map(|column| {
                // The path gives up its space before the layout changes.
                let width = match column.column() {
                    GuiResultColumn::Path => column.width().min(MIN_PATH_WIDTH),
                    _ => column.width(),
                };
                width.max(MIN_COLUMN_WIDTH) as f32 + ui.spacing().item_spacing.x
            })
            .sum::<f32>();
        let mut request = None;
        let mut last_row = 0;
        if required > ui.available_width() {
            self.render_compact_results(ui, &columns, &mut request, &mut last_row);
        } else {
            let spacing = ui.spacing();
            let gaps = columns.len().saturating_sub(1) as f32 * spacing.item_spacing.x;
            let width = ui.available_width() - spacing.scroll.allocated_width() - gaps;
            self.result_layout
                .fit(&columns, self.state.files.is_some(), width);
            egui::ScrollArea::horizontal()
                .id_salt("result_columns")
                .show(ui, |ui| {
                    self.render_result_table(ui, &columns, &mut request, &mut last_row);
                });
            if !ui.input(|input| input.pointer.any_down()) {
                self.save_dragged_widths(&columns);
            }
        }
        self.load_more(last_row);
        if let Some(request) = request {
            self.dispatch_row(ui.ctx(), request);
        }
    }

    pub(super) fn dispatch_row(&mut self, ctx: &egui::Context, request: RowRequest) {
        match request {
            RowRequest::Shelf => self.open_shelf(vec![]),
            RowRequest::Changes(ChangeKind::Undo) => self.review_undo(),
            RowRequest::Changes(ChangeKind::Finish | ChangeKind::Restore) => self.review_recovery(),
            RowRequest::AddToShelf | RowRequest::Changes(_) | RowRequest::Locks => {
                match self.active_scope() {
                    Ok(paths) if !paths.is_empty() => match request {
                        RowRequest::AddToShelf => self.open_shelf(paths),
                        RowRequest::Changes(kind) => {
                            self.start_changes(kind, paths.into_iter().map(|p| (p, None)).collect())
                        }
                        RowRequest::Locks if paths.len() == 1 => {
                            self.show_locks(paths[0].clone(), None)
                        }
                        _ => self.state.last_action_issue = Some("Select one local file.".into()),
                    },
                    Err(error) => self.state.last_action_issue = Some(error.into()),
                    _ => {
                        self.state.last_action_issue =
                            Some("Select one or more files first.".into())
                    }
                }
            }
            RowRequest::Action(action) => {
                let mut shell = PlatformGuiShell { ctx };
                self.state.activate_selected_result(&mut shell, action);
            }
            RowRequest::CopyName => {
                if let Some(index) = self.state.selected_result() {
                    ctx.copy_text(self.state.search_results[index].name.clone());
                }
            }
            RowRequest::Copy => self.copy_files(ctx),
            RowRequest::Recycle => self.ask_to_recycle(),
            RowRequest::Pin => {
                if let Some(path) = self.state.selected_result_path().map(str::to_owned) {
                    self.toggle_pin(&path);
                }
            }
            RowRequest::Preview => {
                if let Some(path) = self.state.selected_result_path().map(str::to_owned) {
                    self.open_preview(ctx, &path);
                }
            }
            RowRequest::Space => {
                let path = self.state.selected_result_path().map(str::to_owned);
                self.open_space(path);
            }
            RowRequest::Tags => {
                let paths = self.active_scope().unwrap_or_default();
                self.open_tags(paths);
            }
            RowRequest::Content => {
                let paths = self.active_scope().unwrap_or_default();
                self.open_content_search(paths, String::new());
            }
            RowRequest::Compare => {
                let paths = self.active_scope().unwrap_or_default();
                self.open_compare(paths.first().cloned(), paths.get(1).cloned());
            }
            RowRequest::Archives => {
                let paths = self.active_scope().unwrap_or_default();
                self.open_archives(paths);
            }
            RowRequest::Convert => {
                let paths = self.active_scope().unwrap_or_default();
                self.open_conversion(paths);
            }
        }
    }

    /// The path (or first visible column) expands to fit the window.
    pub(super) fn save_dragged_widths(&mut self, columns: &[GuiResultColumnPreference]) {
        let mut changed = false;
        let flexible = columns
            .iter()
            .position(|column| column.column() == GuiResultColumn::Path)
            .unwrap_or_default();
        for (index, (column, width)) in columns.iter().zip(&self.result_layout.widths).enumerate() {
            let width = width.round() as u32;
            if index == flexible || width == column.width().max(MIN_COLUMN_WIDTH) {
                continue;
            }
            let kind = column.column();
            for saved in &mut self.state.result_columns {
                if saved.column() == kind {
                    *saved = GuiResultColumnPreference::new(kind, true, width);
                    changed = true;
                }
            }
        }
        if changed {
            self.state.layout_save.schedule();
        }
    }

    /// Follow the service's continuation, including shortened pipe replies.
    pub(super) fn load_more(&mut self, last_row: usize) {
        let count = self.state.search_results.len();
        if self.state.files.is_none()
            && let Some(offset) = self.state.next_offset
            && offset == count
            && offset > 0
            && self.state.search_issue.is_none()
            && self.search_stage.is_none()
            && self.pending_search.is_none()
            && !self.resort
            && last_row + PREFETCH_ROWS >= count
        {
            self.dispatch_search(offset);
        }
    }

    /// Selects or opens the row under the pointer.
    fn row_input(
        &mut self,
        response: &egui::Response,
        index: usize,
        request: &mut Option<RowRequest>,
    ) {
        if self.state.result_generation.is_none()
            || self.tools_open()
            || self.preview.is_some()
            || self.recycle.is_some()
        {
            // Rows of the last query, shown only until the new ones arrive.
            return;
        }
        let modifiers = response.ctx.input(|input| input.modifiers);
        if response.clicked() && modifiers.shift {
            self.state.extend_selection(index);
        } else if response.clicked() && modifiers.command {
            self.state.toggle_result(index);
        } else if response.clicked()
            || (response.secondary_clicked() || response.drag_started())
                && !self.state.is_selected(index)
        {
            self.state.select_result(index);
        }
        if response.drag_started() {
            self.drag_files();
        }
        if response.double_clicked() {
            *request = Some(RowRequest::Action(GuiResultAction::Open));
        }
        let menu = RowMenu {
            files: self.file_actions.is_some(),
            folder: self.state.search_results[index].kind_text == "Folder",
            several: self.state.selected_count() > 1,
            result: true,
        };
        response.context_menu(|ui| row_menu(ui, &menu, request));
    }

    fn row_sense(&self) -> egui::Sense {
        if self.file_actions.is_some() {
            egui::Sense::click_and_drag()
        } else {
            egui::Sense::click()
        }
    }

    /// Two lines per file for narrow windows.
    fn render_compact_results(
        &mut self,
        ui: &mut egui::Ui,
        columns: &[GuiResultColumnPreference],
        request: &mut Option<RowRequest>,
        last_row: &mut usize,
    ) {
        let visible = |kind| columns.iter().any(|column| column.column() == kind);
        let size = visible(GuiResultColumn::Size);
        // Room for one date: the one the list is sorted by, if any.
        let by_creation = matches!(self.state.shown_sort(), Some((GuiSortColumn::Created, _)));
        let date = [GuiResultColumn::Created, GuiResultColumn::Modified]
            .into_iter()
            .filter(|kind| visible(*kind))
            .max_by_key(|kind| (*kind == GuiResultColumn::Created) == by_creation);
        let details = if date.is_some() {
            124.0
        } else if size {
            72.0
        } else {
            0.0
        };
        let terms = highlight_terms(self.state.shown_words());
        let mut table = TableBuilder::new(ui)
            .id_salt(("compact_results", self.state.files.is_some()))
            .sense(self.row_sense())
            .column(Column::remainder().clip(true));
        if std::mem::take(&mut self.scroll_to_selection) {
            table = table.scroll_to_row(self.state.table_selection().unwrap_or_default(), None);
        }
        table.body(|body| {
            body.rows(COMPACT_ROW_HEIGHT, self.state.table_len(), |mut row| {
                *last_row = row.index();
                let Some(index) = self.state.visible_row(row.index()) else {
                    row.col(|ui| {
                        ui.weak("Loading…");
                    });
                    return;
                };
                row.set_selected(self.state.is_selected(index));
                let result = &self.state.search_results[index];
                row.col(|ui| {
                    let colors = theme::palette(ui);
                    let area = ui.max_rect().shrink2(egui::vec2(6.0, 4.0));
                    let (left, right) = area.split_left_right_at_x(area.right() - details);
                    let builder = egui::UiBuilder::new()
                        .max_rect(left)
                        .layout(Layout::left_to_right(Align::Center));
                    ui.scope_builder(builder, |ui| {
                        let folder = result.kind_text == "Folder";
                        let (glyph, color) = theme::file_icon(ui, &result.name, folder);
                        theme::paint_icon(ui, glyph, 20.0, color);
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            highlighted_label(ui, &result.name, &terms, colors.text);
                            let folder = folder_text(&result.path);
                            highlighted_label(ui, &folder, &terms, colors.muted);
                        });
                    });
                    let builder = egui::UiBuilder::new()
                        .max_rect(right)
                        .layout(Layout::top_down(Align::Max));
                    ui.scope_builder(builder, |ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        if size {
                            ui.add(egui::Label::new(&result.size_text).selectable(false));
                        }
                        if let Some(date) = date {
                            let text = RichText::new(result.value(date)).weak();
                            ui.add(egui::Label::new(text).selectable(false));
                        }
                    });
                });
                self.row_input(&row.response(), index, request);
            });
        });
    }

    fn render_sort_menu(&mut self, ui: &mut egui::Ui, columns: &[GuiResultColumnPreference]) {
        let current = columns.iter().find_map(|column| {
            let (sorted, direction) = self.state.shown_sort()?;
            (sorted == sort_column(column.column())).then_some((column.column(), direction))
        });
        let label = match current {
            Some((column, SortDirection::Ascending)) => {
                format!("Sort: {} {SORT_UP}", gui_result_column_label(column))
            }
            Some((column, SortDirection::Descending)) => {
                format!("Sort: {} {SORT_DOWN}", gui_result_column_label(column))
            }
            None if self.state.has_query() && self.state.sort().is_none() => {
                "Sort: Best match".to_owned()
            }
            None => "Sort".to_owned(),
        };
        let label = RichText::new(label).weak();
        ui.menu_button(label, |ui| {
            if self.state.has_query() {
                let best = self.state.sort().is_none();
                let button = egui::Button::selectable(best, "Best match");
                if ui.add(button).clicked() && !best {
                    self.state.replace_sort(None);
                    self.sort_changed();
                }
            }
            for column in columns {
                self.render_sort_button(ui, column.column());
            }
        });
    }

    fn render_sort_button(&mut self, ui: &mut egui::Ui, column: GuiResultColumn) {
        let name = gui_result_column_label(column);
        let direction = self
            .state
            .shown_sort()
            .filter(|(sorted, _)| *sorted == sort_column(column))
            .map(|(_, direction)| direction);
        let (text, state) = match direction {
            Some(SortDirection::Ascending) => (format!("{name} {SORT_UP}"), ", ascending"),
            Some(SortDirection::Descending) => (format!("{name} {SORT_DOWN}"), ", descending"),
            None => (name.to_owned(), ""),
        };
        let colors = theme::palette(ui);
        let text = RichText::new(text).color(if direction.is_some() {
            colors.text
        } else {
            colors.muted
        });
        let button = accessible(
            ui.add(egui::Button::new(text).frame_when_inactive(false))
                .on_hover_text(format!(
                    "Sort by {}. Right-click to choose columns.",
                    name.to_lowercase()
                )),
            &format!("Sort by {}{state}", name.to_lowercase()),
        );
        button.context_menu(|ui| self.render_column_choices(ui));
        if button.clicked() {
            self.state.toggle_sort(sort_column(column));
            self.sort_changed();
        }
    }

    fn sort_changed(&mut self) {
        self.cancel_active_search();
        self.state.search_issue = None;
        self.resort = true;
    }

    pub(super) fn render_column_choices(&mut self, ui: &mut egui::Ui) {
        let columns = self.state.result_columns.clone();
        let only_one = columns.iter().filter(|it| it.is_visible()).count() == 1;
        for preference in columns {
            let column = preference.column();
            let mut visible = preference.is_visible();
            let choice = egui::Checkbox::new(&mut visible, gui_result_column_label(column));
            let last = only_one && preference.is_visible();
            if ui.add_enabled(!last, choice).changed() {
                self.state.set_result_column_visible(column, visible);
            }
        }
    }

    fn render_result_table(
        &mut self,
        ui: &mut egui::Ui,
        columns: &[GuiResultColumnPreference],
        request: &mut Option<RowRequest>,
        last_row: &mut usize,
    ) {
        let terms = highlight_terms(self.state.shown_words());
        let named = columns
            .iter()
            .any(|column| column.column() == GuiResultColumn::Name);
        let mut table = TableBuilder::new(ui)
            .id_salt(("result_table", self.state.files.is_some()))
            .resizable(true)
            .sense(self.row_sense())
            .cell_layout(Layout::left_to_right(Align::Center));
        if std::mem::take(&mut self.scroll_to_selection) {
            table = table.scroll_to_row(self.state.table_selection().unwrap_or_default(), None);
        }
        for width in &self.result_layout.widths {
            table = table.column(
                Column::initial(*width)
                    .at_least(MIN_COLUMN_WIDTH as f32)
                    .clip(true),
            );
        }
        if std::mem::take(&mut self.result_layout.changed) {
            table.reset();
        }

        table
            .header(ROW_HEIGHT, |mut header| {
                for (index, column) in columns.iter().enumerate() {
                    header.col(|ui| {
                        // Remember widths that the user dragged.
                        self.result_layout.widths[index] = ui.max_rect().width();
                        ui.spacing_mut().button_padding.x = 6.0;
                        let layout = cell_layout(column.column());
                        ui.with_layout(layout, |ui| self.render_sort_button(ui, column.column()));
                    });
                }
            })
            .body(|body| {
                body.rows(ROW_HEIGHT, self.state.table_len(), |mut row| {
                    *last_row = row.index();
                    let Some(index) = self.state.visible_row(row.index()) else {
                        row.col(|ui| {
                            ui.weak("Loading…");
                        });
                        return;
                    };
                    row.set_selected(self.state.is_selected(index));
                    let result = &self.state.search_results[index];
                    for column in columns {
                        row.col(|ui| {
                            let colors = theme::palette(ui);
                            ui.add_space(6.0);
                            match column.column() {
                                GuiResultColumn::Name => {
                                    let folder = result.kind_text == "Folder";
                                    let (glyph, color) = theme::file_icon(ui, &result.name, folder);
                                    theme::paint_icon(ui, glyph, 16.0, color);
                                    highlighted_label(ui, &result.name, &terms, colors.text);
                                }
                                GuiResultColumn::Path => {
                                    let text = if named {
                                        folder_text(&result.path)
                                    } else {
                                        windows_path(&result.path)
                                    };
                                    highlighted_label(ui, &text, &terms, colors.muted);
                                }
                                kind => {
                                    let text = RichText::new(result.value(kind));
                                    ui.with_layout(cell_layout(kind), |ui| {
                                        if kind == GuiResultColumn::Size {
                                            ui.add_space(6.0);
                                        }
                                        let label = egui::Label::new(text.color(colors.muted));
                                        ui.add(label.truncate().selectable(false));
                                    });
                                }
                            }
                        });
                    }
                    self.row_input(&row.response(), index, request);
                });
            });
    }
}

/// Numbers line up on the right.
fn cell_layout(column: GuiResultColumn) -> Layout {
    if column == GuiResultColumn::Size {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    }
}

fn highlighted_label(ui: &mut egui::Ui, text: &str, terms: &[Vec<char>], color: egui::Color32) {
    let font = egui::TextStyle::Body.resolve(ui.style());
    let job = highlighted(text, terms, font, color, theme::palette(ui).accent);
    ui.add(egui::Label::new(job).truncate().selectable(false));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_type_filter_replaces_only_the_previous_filter() {
        assert_eq!(with_filter("", "type:picture"), "type:picture ");
        assert_eq!(
            with_filter("type:picture \"my  trip\" size:>1MB", "type:video"),
            "type:video \"my  trip\" size:>1MB"
        );
        assert_eq!(with_filter("type:video trip", ""), "trip");
        assert_eq!(active_filter("type:video trip"), "type:video");
        assert_eq!(active_filter("trip -type:video"), "");
        for (_, term) in TYPE_FILTERS.iter().skip(1) {
            assert!(ffinder_query_engine::parse_query(term).is_ok(), "{term}");
        }
        for (query, _) in EXAMPLES {
            assert!(ffinder_query_engine::parse_query(query).is_ok(), "{query}");
        }
    }

    #[test]
    fn everyday_words_offer_a_filter_that_replaces_them() {
        let queries = |query: &str| {
            let found = suggested_filters(query).into_iter();
            found.map(|(_, query)| query).collect::<Vec<_>>()
        };
        assert_eq!(queries("report Last Week"), ["report modified:week "]);
        assert_eq!(
            queries("big videos today"),
            ["big videos modified:today ", "size:big videos today "]
        );
        for query in ["week", "bigger", "\"big plan\"", "size:big", ""] {
            assert!(queries(query).is_empty(), "{query}");
        }
        for (_, _, term) in PLAIN_WORDS {
            assert!(ffinder_query_engine::parse_query(term).is_ok(), "{term}");
        }
    }

    #[test]
    fn matches_are_marked_without_changing_the_text() {
        let plain = egui::Color32::BLACK;
        let found = egui::Color32::RED;
        let marked = |text: &str, query: &str| {
            let terms = highlight_terms(query);
            let job = highlighted(text, &terms, egui::FontId::default(), plain, found);
            assert_eq!(job.text, text);
            job.sections
                .iter()
                .filter(|section| section.format.color == found)
                .map(|section| job.text[section.byte_range.clone()].to_owned())
                .collect::<Vec<_>>()
        };
        assert_eq!(marked("Report-report.PDF", "report"), ["Report", "report"]);
        assert_eq!(marked("Звіт İ 2026.txt", "звіт 2026"), ["Звіт", "2026"]);
        assert_eq!(marked("aaa", "aa"), ["aaa"]);
        assert_eq!(marked("C:\\src\\app", "src/app"), ["src\\app"]);
        assert!(marked("draft.pdf", "-draft ext:pdf").is_empty());
        assert!(marked("", "x").is_empty());
    }

    #[test]
    fn folders_and_counts_read_naturally() {
        assert_eq!(folder_text("C:/Users/Sam/a.txt"), "C:\\Users\\Sam");
        assert_eq!(folder_text("C:/a.txt"), "C:\\");
        assert_eq!(folder_text("a.txt"), "");
        assert_eq!(count_text(0), "0");
        assert_eq!(count_text(999), "999");
        assert_eq!(count_text(9_623_117), "9,623,117");
    }
}
