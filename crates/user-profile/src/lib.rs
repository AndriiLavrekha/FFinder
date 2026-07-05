//! Local user-profile data boundaries for FFinder.

use std::error::Error;
use std::fmt;
use std::path::{Path, PathBuf};

const USER_PROFILE_HEADER: &str = "FFINDER-USER-PROFILE\t1";
const FILE_LIST_HEADER: &str = "FFINDER-FILE-LIST\t1";
const DEFAULT_PROFILE_DIRECTORY: &str = "FFinder";
const DEFAULT_PROFILE_FILE: &str = "profile.ffprofile";

pub fn default_profile_path(
    local_app_data_root: impl AsRef<Path>,
) -> Result<PathBuf, ProfilePathError> {
    let local_app_data_root = local_app_data_root.as_ref();
    if local_app_data_root.as_os_str().is_empty() {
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UserProfile {
    settings: UserProfileSettings,
    search_history: Vec<String>,
    run_history: Vec<String>,
    saved_filters: Vec<SavedFilter>,
    bookmarks: Vec<Bookmark>,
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

        output
    }

    pub fn from_project_text(input: &str) -> Result<Self, ProfileFormatError> {
        let mut lines = input.lines();
        let header = lines.next().ok_or(ProfileFormatError::MissingHeader)?;
        if header != USER_PROFILE_HEADER {
            return Err(ProfileFormatError::UnsupportedHeader);
        }

        let mut profile = Self::new(UserProfileSettings::history_disabled());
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
                _ => return Err(ProfileFormatError::InvalidField),
            }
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
