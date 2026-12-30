//! Local user-profile data boundaries for FFinder.

#![forbid(unsafe_code)]

pub mod collections;
pub mod launcher;
pub mod providers;
pub mod tags;
pub use collections::FileStamp;

use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

const USER_PROFILE_HEADER_V1: &str = "FFINDER-USER-PROFILE\t1";
const USER_PROFILE_HEADER: &str = "FFINDER-USER-PROFILE\t2";
const FILE_LIST_HEADER: &str = "FFINDER-FILE-LIST\t1";
const DEFAULT_PROFILE_DIRECTORY: &str = "FFinder";
const DEFAULT_PROFILE_FILE: &str = "profile.ffprofile";

pub fn default_profile_path(
    local_app_data_root: impl AsRef<Path>,
) -> Result<PathBuf, ProfilePathError> {
    let local_app_data_root = local_app_data_root.as_ref();
    if local_app_data_root.as_os_str().is_empty()
        || (cfg!(windows) && !local_app_data_root.is_absolute())
    {
        return Err(ProfilePathError::MissingLocalAppDataRoot);
    }
    Ok(local_app_data_root
        .join(DEFAULT_PROFILE_DIRECTORY)
        .join(DEFAULT_PROFILE_FILE))
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProfilePathError {
    MissingLocalAppDataRoot,
}

impl fmt::Display for ProfilePathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingLocalAppDataRoot => write!(f, "missing local app data root"),
        }
    }
}

impl Error for ProfilePathError {}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserProfileSettings {
    history_enabled: bool,
    max_history_entries: usize,
}

impl UserProfileSettings {
    #[must_use]
    pub fn history_disabled() -> Self {
        Self {
            history_enabled: false,
            max_history_entries: 0,
        }
    }

    /// Turned off by the user. Keeps the limit for later.
    #[must_use]
    pub fn history_off(max_history_entries: usize) -> Self {
        Self {
            history_enabled: false,
            max_history_entries,
        }
    }

    #[must_use]
    pub fn history_enabled(max_history_entries: usize) -> Self {
        Self {
            history_enabled: true,
            max_history_entries,
        }
    }

    #[must_use]
    pub fn is_history_enabled(&self) -> bool {
        self.history_enabled
    }

    #[must_use]
    pub fn max_history_entries(&self) -> usize {
        self.max_history_entries
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuiPanelPreference {
    Search,
    Settings,
    Diagnostics,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct WindowGeometry {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

impl WindowGeometry {
    #[must_use]
    pub const fn new(x: i32, y: i32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[must_use]
    pub const fn x(&self) -> i32 {
        self.x
    }

    #[must_use]
    pub const fn y(&self) -> i32 {
        self.y
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuiSortColumnPreference {
    Name,
    Path,
    Size,
    Modified,
    Created,
    Kind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SortDirectionPreference {
    Ascending,
    Descending,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuiSortPreference {
    column: GuiSortColumnPreference,
    direction: SortDirectionPreference,
}

impl GuiSortPreference {
    #[must_use]
    pub const fn new(column: GuiSortColumnPreference, direction: SortDirectionPreference) -> Self {
        Self { column, direction }
    }

    #[must_use]
    pub const fn column(&self) -> GuiSortColumnPreference {
        self.column
    }

    #[must_use]
    pub const fn direction(&self) -> SortDirectionPreference {
        self.direction
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GuiResultColumn {
    Name,
    Path,
    Size,
    Modified,
    Created,
    Kind,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GuiResultColumnPreference {
    column: GuiResultColumn,
    visible: bool,
    width: u32,
}

impl GuiResultColumnPreference {
    #[must_use]
    pub const fn new(column: GuiResultColumn, visible: bool, width: u32) -> Self {
        Self {
            column,
            visible,
            width,
        }
    }

    #[must_use]
    pub const fn column(&self) -> GuiResultColumn {
        self.column
    }

    #[must_use]
    pub const fn is_visible(&self) -> bool {
        self.visible
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GuiPreferences {
    panel: GuiPanelPreference,
    window_geometry: Option<WindowGeometry>,
    sort: Option<GuiSortPreference>,
    search_sort: Option<GuiSortPreference>,
    shortcut: Option<String>,
    space_map: bool,
    result_columns: Vec<GuiResultColumnPreference>,
    metadata_warning_accepted: bool,
}

/// Fits a day with its time.
const DATE_WIDTH: u32 = 130;

/// Fits the name of a file type with its extension.
const TYPE_WIDTH: u32 = 140;

/// All columns in their order.
fn columns(widths: [u32; 6], show_type: bool) -> Vec<GuiResultColumnPreference> {
    use GuiResultColumn::{Created, Kind, Modified, Name, Path, Size};
    [Name, Path, Size, Modified, Created, Kind]
        .into_iter()
        .zip(widths)
        .map(|(column, width)| {
            let visible = show_type || column != Kind;
            GuiResultColumnPreference::new(column, visible, width)
        })
        .collect()
}

impl Default for GuiPreferences {
    fn default() -> Self {
        Self {
            panel: GuiPanelPreference::Search,
            window_geometry: None,
            sort: None,
            search_sort: None,
            shortcut: None,
            space_map: false,
            result_columns: columns([320, 360, 90, 140, 140, TYPE_WIDTH], false),
            metadata_warning_accepted: false,
        }
    }
}

impl GuiPreferences {
    #[must_use]
    pub fn new(
        panel: GuiPanelPreference,
        window_geometry: Option<WindowGeometry>,
        sort: Option<GuiSortPreference>,
        result_columns: Vec<GuiResultColumnPreference>,
        metadata_warning_accepted: bool,
    ) -> Self {
        Self {
            panel,
            window_geometry,
            sort,
            search_sort: None,
            shortcut: None,
            space_map: false,
            result_columns,
            metadata_warning_accepted,
        }
    }

    /// The order of search results. Without one, the best match is first.
    #[must_use]
    pub const fn with_search_sort(mut self, sort: Option<GuiSortPreference>) -> Self {
        self.search_sort = sort;
        self
    }

    /// Shows disk space as a map instead of bars.
    #[must_use]
    pub const fn with_space_map(mut self, space_map: bool) -> Self {
        self.space_map = space_map;
        self
    }

    #[must_use]
    pub const fn space_map(&self) -> bool {
        self.space_map
    }

    /// The keys that open the window, in the text form of the GUI.
    #[must_use]
    pub fn with_shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    #[must_use]
    pub const fn search_sort(&self) -> Option<GuiSortPreference> {
        self.search_sort
    }

    #[must_use]
    pub fn shortcut(&self) -> Option<&str> {
        self.shortcut.as_deref()
    }

    #[must_use]
    pub const fn panel(&self) -> GuiPanelPreference {
        self.panel
    }

    #[must_use]
    pub const fn window_geometry(&self) -> Option<WindowGeometry> {
        self.window_geometry
    }

    #[must_use]
    pub const fn sort(&self) -> Option<GuiSortPreference> {
        self.sort
    }

    #[must_use]
    pub fn result_columns(&self) -> &[GuiResultColumnPreference] {
        &self.result_columns
    }

    #[must_use]
    pub const fn is_metadata_warning_accepted(&self) -> bool {
        self.metadata_warning_accepted
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserProfile {
    settings: UserProfileSettings,
    search_history: Vec<String>,
    run_history: Vec<String>,
    saved_filters: Vec<SavedFilter>,
    bookmarks: Vec<Bookmark>,
    gui_preferences: GuiPreferences,
}

impl UserProfile {
    #[must_use]
    pub fn new(settings: UserProfileSettings) -> Self {
        Self {
            settings,
            search_history: Vec::new(),
            run_history: Vec::new(),
            saved_filters: Vec::new(),
            bookmarks: Vec::new(),
            gui_preferences: GuiPreferences::default(),
        }
    }

    pub fn record_search(&mut self, query: impl Into<String>) {
        if self.settings.history_enabled {
            record_recent(
                &mut self.search_history,
                query.into(),
                self.settings.max_history_entries,
            );
        }
    }

    pub fn record_run(&mut self, path: impl Into<String>) {
        if self.settings.history_enabled {
            record_recent(
                &mut self.run_history,
                path.into(),
                self.settings.max_history_entries,
            );
        }
    }

    pub fn add_saved_filter(&mut self, filter: SavedFilter) {
        self.saved_filters
            .retain(|existing| existing.name != filter.name);
        self.saved_filters.push(filter);
    }

    pub fn add_bookmark(&mut self, bookmark: Bookmark) {
        self.bookmarks
            .retain(|existing| existing.name != bookmark.name);
        self.bookmarks.push(bookmark);
    }

    pub fn remove_bookmark(&mut self, name: &str) {
        self.bookmarks.retain(|entry| entry.name != name);
    }

    pub fn remove_saved_filter(&mut self, name: &str) {
        self.saved_filters.retain(|entry| entry.name != name);
    }

    pub fn set_gui_preferences(&mut self, preferences: GuiPreferences) {
        self.gui_preferences = preferences;
    }

    #[must_use]
    pub fn settings(&self) -> &UserProfileSettings {
        &self.settings
    }

    #[must_use]
    pub fn search_history(&self) -> &[String] {
        &self.search_history
    }

    #[must_use]
    pub fn run_history(&self) -> &[String] {
        &self.run_history
    }

    #[must_use]
    pub fn saved_filters(&self) -> &[SavedFilter] {
        &self.saved_filters
    }

    #[must_use]
    pub fn bookmarks(&self) -> &[Bookmark] {
        &self.bookmarks
    }

    #[must_use]
    pub fn gui_preferences(&self) -> &GuiPreferences {
        &self.gui_preferences
    }

    #[must_use]
    pub fn to_project_text(&self) -> String {
        let mut output = String::new();
        output.push_str(USER_PROFILE_HEADER);
        output.push('\n');
        output.push_str("history_enabled\t");
        output.push_str(if self.settings.history_enabled {
            "true"
        } else {
            "false"
        });
        output.push('\n');
        output.push_str("history_limit\t");
        output.push_str(&self.settings.max_history_entries.to_string());
        output.push('\n');

        for query in &self.search_history {
            output.push_str("search\t");
            output.push_str(&escape_field(query));
            output.push('\n');
        }
        for path in &self.run_history {
            output.push_str("run\t");
            output.push_str(&escape_field(path));
            output.push('\n');
        }
        for filter in &self.saved_filters {
            output.push_str("filter\t");
            output.push_str(&escape_field(&filter.name));
            output.push('\t');
            output.push_str(&escape_field(&filter.query));
            output.push('\n');
        }
        for bookmark in &self.bookmarks {
            output.push_str("bookmark\t");
            output.push_str(&escape_field(&bookmark.name));
            output.push('\t');
            output.push_str(&escape_field(&bookmark.path));
            output.push('\n');
        }
        output.push_str("gui_panel\t");
        output.push_str(gui_panel_to_text(self.gui_preferences.panel));
        output.push('\n');
        if let Some(geometry) = self.gui_preferences.window_geometry {
            output.push_str("window_geometry\t");
            output.push_str(&geometry.x.to_string());
            output.push('\t');
            output.push_str(&geometry.y.to_string());
            output.push('\t');
            output.push_str(&geometry.width.to_string());
            output.push('\t');
            output.push_str(&geometry.height.to_string());
            output.push('\n');
        }
        let preferences = &self.gui_preferences;
        for (name, sort) in [
            ("gui_sort", preferences.sort),
            ("gui_search_sort", preferences.search_sort),
        ] {
            let Some(sort) = sort else {
                continue;
            };
            output.push_str(name);
            output.push('\t');
            output.push_str(gui_sort_column_to_text(sort.column));
            output.push('\t');
            output.push_str(sort_direction_to_text(sort.direction));
            output.push('\n');
        }
        // Only the choice that differs, so that older versions can read
        // the profile of everyone else.
        if preferences.space_map {
            output.push_str("gui_space\tmap\n");
        }
        if let Some(shortcut) = &preferences.shortcut {
            output.push_str("gui_shortcut\t");
            output.push_str(&escape_field(shortcut));
            output.push('\n');
        }
        for column in &self.gui_preferences.result_columns {
            output.push_str("gui_column\t");
            output.push_str(gui_result_column_to_text(column.column));
            output.push('\t');
            output.push_str(if column.visible { "true" } else { "false" });
            output.push('\t');
            output.push_str(&column.width.to_string());
            output.push('\n');
        }
        output.push_str("metadata_warning_accepted\t");
        output.push_str(if self.gui_preferences.metadata_warning_accepted {
            "true"
        } else {
            "false"
        });
        output.push('\n');

        output
    }

    pub fn from_project_text(input: &str) -> Result<Self, ProfileFormatError> {
        let mut lines = input.lines();
        let header = lines.next().ok_or(ProfileFormatError::MissingHeader)?;
        let is_v2 = match header {
            USER_PROFILE_HEADER => true,
            USER_PROFILE_HEADER_V1 => false,
            _ => return Err(ProfileFormatError::UnsupportedHeader),
        };

        let mut profile = Self::new(UserProfileSettings::history_disabled());
        let mut saw_gui_columns = false;
        let mut location = None;
        for line in lines {
            if line.is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.as_slice() {
                ["history_enabled", value] => {
                    profile.settings.history_enabled = parse_bool(value)?;
                }
                ["history_limit", value] => {
                    profile.settings.max_history_entries = value
                        .parse::<usize>()
                        .map_err(|_| ProfileFormatError::InvalidField)?;
                }
                ["search", query] => profile.search_history.push(unescape_field(query)?),
                ["run", path] => profile.run_history.push(unescape_field(path)?),
                ["filter", name, query] => profile.saved_filters.push(SavedFilter::new(
                    unescape_field(name)?,
                    unescape_field(query)?,
                )),
                ["bookmark", name, path] => profile
                    .bookmarks
                    .push(Bookmark::new(unescape_field(name)?, unescape_field(path)?)),
                ["gui_panel", panel] if is_v2 => {
                    profile.gui_preferences.panel = parse_gui_panel(panel)?;
                }
                ["window_geometry", x, y, width, height] if is_v2 => {
                    profile.gui_preferences.window_geometry =
                        Some(parse_window_geometry(x, y, width, height)?);
                }
                // Up to 0.5.0 a column showed the indexed drive or folder.
                ["gui_sort" | "gui_search_sort", "source", _] if is_v2 => {}
                ["gui_column", "source", visible, width] if is_v2 => {
                    location = Some((*visible, *width));
                }
                [name @ ("gui_sort" | "gui_search_sort"), column, direction] if is_v2 => {
                    let sort = Some(GuiSortPreference::new(
                        parse_gui_sort_column(column)?,
                        parse_sort_direction(direction)?,
                    ));
                    if *name == "gui_sort" {
                        profile.gui_preferences.sort = sort;
                    } else {
                        profile.gui_preferences.search_sort = sort;
                    }
                }
                ["gui_space", view] if is_v2 => {
                    profile.gui_preferences.space_map = *view == "map";
                }
                ["gui_shortcut", shortcut] if is_v2 => {
                    profile.gui_preferences.shortcut = Some(unescape_field(shortcut)?);
                }
                ["gui_column", column, visible, width] if is_v2 => {
                    if !saw_gui_columns {
                        profile.gui_preferences.result_columns.clear();
                        saw_gui_columns = true;
                    }
                    let column = parse_gui_result_column(column)?;
                    if profile
                        .gui_preferences
                        .result_columns
                        .iter()
                        .any(|existing| existing.column == column)
                    {
                        return Err(ProfileFormatError::InvalidField);
                    }
                    let width = width
                        .parse::<u32>()
                        .map_err(|_| ProfileFormatError::InvalidField)?;
                    if width == 0 {
                        return Err(ProfileFormatError::InvalidField);
                    }
                    profile
                        .gui_preferences
                        .result_columns
                        .push(GuiResultColumnPreference::new(
                            column,
                            parse_bool(visible)?,
                            width,
                        ));
                }
                ["metadata_warning_accepted", value] if is_v2 => {
                    profile.gui_preferences.metadata_warning_accepted = parse_bool(value)?;
                }
                _ => return Err(ProfileFormatError::InvalidField),
            }
        }
        if is_v2 && !saw_gui_columns {
            profile.gui_preferences.result_columns = GuiPreferences::default().result_columns;
        }
        // Profiles from before 0.4.3 have no creation date, and their
        // modification date had no time.
        let columns = &mut profile.gui_preferences.result_columns;
        let position = |wanted| columns.iter().position(|column| column.column == wanted);
        if let (Some(modified), None) = (
            position(GuiResultColumn::Modified),
            position(GuiResultColumn::Created),
        ) {
            let column = &mut columns[modified];
            column.width = column.width.max(DATE_WIDTH);
            let created = GuiResultColumnPreference {
                column: GuiResultColumn::Created,
                ..*column
            };
            columns.insert(modified + 1, created);
        }
        // Up to 0.4.5 every profile stored these defaults. Nobody chose them,
        // and the new ones differ in width, so this never undoes a choice.
        if location == Some(("true", "120"))
            && *columns == self::columns([180, 320, 80, DATE_WIDTH, DATE_WIDTH, 80], true)
        {
            *columns = GuiPreferences::default().result_columns;
        } else if location.is_some() {
            // The type was only "File" or "Folder" then.
            for column in columns.iter_mut() {
                if column.column == GuiResultColumn::Kind {
                    column.width = column.width.max(TYPE_WIDTH);
                }
            }
        }
        if !columns.iter().any(|column| column.visible) {
            *columns = GuiPreferences::default().result_columns;
        }
        profile.trim_history();
        Ok(profile)
    }

    fn trim_history(&mut self) {
        if !self.settings.history_enabled {
            self.search_history.clear();
            self.run_history.clear();
            return;
        }
        self.search_history
            .truncate(self.settings.max_history_entries);
        self.run_history.truncate(self.settings.max_history_entries);
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SavedFilter {
    name: String,
    query: String,
}

impl SavedFilter {
    #[must_use]
    pub fn new(name: impl Into<String>, query: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            query: query.into(),
        }
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Bookmark {
    name: String,
    path: String,
}

impl Bookmark {
    #[must_use]
    pub fn new(name: impl Into<String>, path: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            path: path.into(),
        }
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileListEntry {
    path: String,
    source: String,
}

impl FileListEntry {
    #[must_use]
    pub fn new(path: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            source: source.into(),
        }
    }

    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    #[must_use]
    pub fn source(&self) -> &str {
        &self.source
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FileListExport {
    entries: Vec<FileListEntry>,
}

impl FileListExport {
    #[must_use]
    pub fn new() -> Self {
        Self {
            entries: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_entry(mut self, entry: FileListEntry) -> Self {
        self.entries.push(entry);
        self
    }

    #[must_use]
    pub fn entries(&self) -> &[FileListEntry] {
        &self.entries
    }

    #[must_use]
    pub fn to_project_text(&self) -> String {
        let mut output = String::new();
        output.push_str(FILE_LIST_HEADER);
        output.push('\n');
        for entry in &self.entries {
            output.push_str("file\t");
            output.push_str(&escape_field(&entry.path));
            output.push('\t');
            output.push_str(&escape_field(&entry.source));
            output.push('\n');
        }
        output
    }

    pub fn from_project_text(input: &str) -> Result<Self, ProfileFormatError> {
        let mut lines = input.lines();
        let header = lines.next().ok_or(ProfileFormatError::MissingHeader)?;
        if header != FILE_LIST_HEADER {
            return Err(ProfileFormatError::UnsupportedHeader);
        }

        let mut export = Self::new();
        for line in lines {
            if line.is_empty() {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            match fields.as_slice() {
                ["file", path, source] => export.entries.push(FileListEntry::new(
                    unescape_field(path)?,
                    unescape_field(source)?,
                )),
                _ => return Err(ProfileFormatError::InvalidField),
            }
        }
        Ok(export)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ProfileFormatError {
    MissingHeader,
    UnsupportedHeader,
    InvalidField,
    InvalidEscape,
}

impl fmt::Display for ProfileFormatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingHeader => write!(f, "missing profile header"),
            Self::UnsupportedHeader => write!(f, "unsupported profile header"),
            Self::InvalidField => write!(f, "invalid profile field"),
            Self::InvalidEscape => write!(f, "invalid profile escape"),
        }
    }
}

impl Error for ProfileFormatError {}

fn record_recent(history: &mut Vec<String>, value: String, limit: usize) {
    if limit == 0 || value.is_empty() {
        return;
    }
    history.retain(|existing| existing != &value);
    history.insert(0, value);
    history.truncate(limit);
}

fn parse_bool(value: &str) -> Result<bool, ProfileFormatError> {
    match value {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(ProfileFormatError::InvalidField),
    }
}

fn gui_panel_to_text(value: GuiPanelPreference) -> &'static str {
    match value {
        GuiPanelPreference::Search => "search",
        GuiPanelPreference::Settings => "settings",
        GuiPanelPreference::Diagnostics => "diagnostics",
    }
}

fn parse_gui_panel(value: &str) -> Result<GuiPanelPreference, ProfileFormatError> {
    match value {
        "search" => Ok(GuiPanelPreference::Search),
        "settings" => Ok(GuiPanelPreference::Settings),
        "diagnostics" => Ok(GuiPanelPreference::Diagnostics),
        _ => Err(ProfileFormatError::InvalidField),
    }
}

fn gui_sort_column_to_text(value: GuiSortColumnPreference) -> &'static str {
    match value {
        GuiSortColumnPreference::Name => "name",
        GuiSortColumnPreference::Path => "path",
        GuiSortColumnPreference::Size => "size",
        GuiSortColumnPreference::Modified => "modified",
        GuiSortColumnPreference::Created => "created",
        GuiSortColumnPreference::Kind => "kind",
    }
}

fn parse_gui_sort_column(value: &str) -> Result<GuiSortColumnPreference, ProfileFormatError> {
    match value {
        "name" => Ok(GuiSortColumnPreference::Name),
        "path" => Ok(GuiSortColumnPreference::Path),
        "size" => Ok(GuiSortColumnPreference::Size),
        "modified" => Ok(GuiSortColumnPreference::Modified),
        "created" => Ok(GuiSortColumnPreference::Created),
        "kind" => Ok(GuiSortColumnPreference::Kind),
        _ => Err(ProfileFormatError::InvalidField),
    }
}

fn sort_direction_to_text(value: SortDirectionPreference) -> &'static str {
    match value {
        SortDirectionPreference::Ascending => "ascending",
        SortDirectionPreference::Descending => "descending",
    }
}

fn parse_sort_direction(value: &str) -> Result<SortDirectionPreference, ProfileFormatError> {
    match value {
        "ascending" => Ok(SortDirectionPreference::Ascending),
        "descending" => Ok(SortDirectionPreference::Descending),
        _ => Err(ProfileFormatError::InvalidField),
    }
}

fn gui_result_column_to_text(value: GuiResultColumn) -> &'static str {
    match value {
        GuiResultColumn::Name => "name",
        GuiResultColumn::Path => "path",
        GuiResultColumn::Size => "size",
        GuiResultColumn::Modified => "modified",
        GuiResultColumn::Created => "created",
        GuiResultColumn::Kind => "kind",
    }
}

fn parse_gui_result_column(value: &str) -> Result<GuiResultColumn, ProfileFormatError> {
    match value {
        "name" => Ok(GuiResultColumn::Name),
        "path" => Ok(GuiResultColumn::Path),
        "size" => Ok(GuiResultColumn::Size),
        "modified" => Ok(GuiResultColumn::Modified),
        "created" => Ok(GuiResultColumn::Created),
        "kind" => Ok(GuiResultColumn::Kind),
        _ => Err(ProfileFormatError::InvalidField),
    }
}

fn parse_window_geometry(
    x: &str,
    y: &str,
    width: &str,
    height: &str,
) -> Result<WindowGeometry, ProfileFormatError> {
    let x = x
        .parse::<i32>()
        .map_err(|_| ProfileFormatError::InvalidField)?;
    let y = y
        .parse::<i32>()
        .map_err(|_| ProfileFormatError::InvalidField)?;
    let width = width
        .parse::<u32>()
        .map_err(|_| ProfileFormatError::InvalidField)?;
    let height = height
        .parse::<u32>()
        .map_err(|_| ProfileFormatError::InvalidField)?;
    if width == 0 || height == 0 {
        return Err(ProfileFormatError::InvalidField);
    }
    Ok(WindowGeometry::new(x, y, width, height))
}

fn escape_field(value: &str) -> String {
    let mut escaped = String::new();
    for ch in value.chars() {
        match ch {
            '%' => escaped.push_str("%25"),
            '\t' => escaped.push_str("%09"),
            '\n' => escaped.push_str("%0A"),
            '\r' => escaped.push_str("%0D"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn unescape_field(value: &str) -> Result<String, ProfileFormatError> {
    let mut output = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            output.push(ch);
            continue;
        }

        let high = chars.next().ok_or(ProfileFormatError::InvalidEscape)?;
        let low = chars.next().ok_or(ProfileFormatError::InvalidEscape)?;
        match (high, low) {
            ('2', '5') => output.push('%'),
            ('0', '9') => output.push('\t'),
            ('0', 'A') => output.push('\n'),
            ('0', 'D') => output.push('\r'),
            _ => return Err(ProfileFormatError::InvalidEscape),
        }
    }
    Ok(output)
}
