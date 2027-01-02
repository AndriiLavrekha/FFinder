//! Folder indexing fallback boundaries for FFinder.

#![forbid(unsafe_code)]

use chrono::{DateTime, Datelike, Local};
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ffinder_core_model::{ItemId, ItemKind};
use ffinder_query_engine::{
    FileTimes, FolderRows, SearchDocument, SearchResultSource, entry_order,
};
use std::time::SystemTime;

mod listing;
mod recheck;
use listing::{Entry, Finish, Lister, ReadAhead};
pub use recheck::{ChangedPaths, recheck_folders, recheck_paths};

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderRootId(String);

impl FolderRootId {
    pub fn new(value: impl Into<String>) -> Result<Self, FolderConfigError> {
        let value = value.into();
        if value.is_empty()
            || value
                .chars()
                .any(|ch| ch.is_whitespace() || matches!(ch, '/' | '\\' | ':' | '\0'))
        {
            return Err(FolderConfigError::InvalidRootId);
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderRootConfig {
    id: FolderRootId,
    root_path: PathBuf,
    include_rules: Vec<FolderRule>,
    exclude_rules: Vec<FolderRule>,
}

impl FolderRootConfig {
    #[must_use]
    pub fn new(id: FolderRootId, root_path: PathBuf) -> Self {
        Self {
            id,
            root_path,
            include_rules: Vec::new(),
            exclude_rules: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_include_rules(mut self, rules: Vec<FolderRule>) -> Self {
        self.include_rules = rules;
        self
    }

    #[must_use]
    pub fn with_exclude_rules(mut self, rules: Vec<FolderRule>) -> Self {
        self.exclude_rules = rules;
        self
    }

    #[must_use]
    pub fn id(&self) -> &FolderRootId {
        &self.id
    }

    #[must_use]
    pub fn root_path(&self) -> &Path {
        &self.root_path
    }

    #[must_use]
    pub fn include_rules(&self) -> &[FolderRule] {
        &self.include_rules
    }

    #[must_use]
    pub fn exclude_rules(&self) -> &[FolderRule] {
        &self.exclude_rules
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FolderRule {
    Prefix(String),
    Suffix(String),
    Contains(String),
    Name(String),
}

impl FolderRule {
    pub fn prefix(value: impl Into<String>) -> Result<Self, FolderConfigError> {
        let value = normalize_rule_path(value.into())?;
        Ok(Self::Prefix(value))
    }

    pub fn suffix(value: impl Into<String>) -> Result<Self, FolderConfigError> {
        let value = value.into();
        if value.is_empty() || value.contains('\0') {
            return Err(FolderConfigError::InvalidRule);
        }
        Ok(Self::Suffix(value))
    }

    pub fn contains(value: impl Into<String>) -> Result<Self, FolderConfigError> {
        let value = value.into();
        if value.is_empty() || value.contains('\0') {
            return Err(FolderConfigError::InvalidRule);
        }
        Ok(Self::Contains(value))
    }

    pub fn name(value: impl Into<String>) -> Result<Self, FolderConfigError> {
        let value = value.into();
        if value.is_empty() || value.contains(['/', '\\', '\0']) {
            return Err(FolderConfigError::InvalidRule);
        }
        Ok(Self::Name(value))
    }

    fn matches(&self, relative: &str, name: &str) -> bool {
        match self {
            Self::Prefix(prefix) => relative.starts_with(prefix),
            Self::Suffix(suffix) => relative.ends_with(suffix),
            Self::Contains(value) => relative.contains(value),
            Self::Name(value) => name == value,
        }
    }

    fn as_parts(&self) -> (&'static str, &str) {
        match self {
            Self::Prefix(value) => ("prefix", value),
            Self::Suffix(value) => ("suffix", value),
            Self::Contains(value) => ("contains", value),
            Self::Name(value) => ("name", value),
        }
    }

    fn from_parts(kind: &str, value: &str) -> Result<Self, FolderConfigStoreError> {
        match kind {
            "prefix" => Self::prefix(value).map_err(FolderConfigStoreError::Config),
            "suffix" => Self::suffix(value).map_err(FolderConfigStoreError::Config),
            "contains" => Self::contains(value).map_err(FolderConfigStoreError::Config),
            "name" => Self::name(value).map_err(FolderConfigStoreError::Config),
            _ => Err(FolderConfigStoreError::InvalidRecord),
        }
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct FolderRootConfigStore {
    roots: Vec<FolderRootConfig>,
}

impl FolderRootConfigStore {
    #[must_use]
    pub const fn new() -> Self {
        Self { roots: Vec::new() }
    }

    pub fn add(&mut self, root: FolderRootConfig) -> Result<(), FolderConfigStoreError> {
        if self.roots.iter().any(|existing| existing.id == root.id) {
            return Err(FolderConfigStoreError::DuplicateRootId);
        }
        self.roots.push(root);
        Ok(())
    }

    #[must_use]
    pub fn remove(&mut self, id: &FolderRootId) -> bool {
        let Some(index) = self.roots.iter().position(|root| &root.id == id) else {
            return false;
        };
        self.roots.remove(index);
        true
    }

    #[must_use]
    pub fn roots(&self) -> &[FolderRootConfig] {
        &self.roots
    }

    pub fn replace_exclusions(&mut self, id: &FolderRootId, rules: Vec<FolderRule>) {
        if let Some(root) = self.roots.iter_mut().find(|root| root.id() == id) {
            root.exclude_rules = rules;
        }
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = String::from("ffinder-folder-roots-v1\n");
        for root in &self.roots {
            text.push_str("root\t");
            text.push_str(root.id.as_str());
            text.push('\t');
            text.push_str(&escape_field(&root.root_path.to_string_lossy()));
            text.push('\n');
            for rule in root.include_rules() {
                let (kind, value) = rule.as_parts();
                text.push_str("include\t");
                text.push_str(kind);
                text.push('\t');
                text.push_str(&escape_field(value));
                text.push('\n');
            }
            for rule in root.exclude_rules() {
                let (kind, value) = rule.as_parts();
                text.push_str("exclude\t");
                text.push_str(kind);
                text.push('\t');
                text.push_str(&escape_field(value));
                text.push('\n');
            }
            text.push_str("end\n");
        }
        text
    }

    pub fn from_text(text: &str) -> Result<Self, FolderConfigStoreError> {
        let mut lines = text.lines();
        if lines.next() != Some("ffinder-folder-roots-v1") {
            return Err(FolderConfigStoreError::UnknownFormat);
        }

        let mut store = Self::new();
        let mut current: Option<PendingFolderRootConfig> = None;
        for line in lines {
            let fields: Vec<_> = line.split('\t').collect();
            match fields.as_slice() {
                ["root", id, path] => {
                    if current.is_some() {
                        return Err(FolderConfigStoreError::InvalidRecord);
                    }
                    current = Some(PendingFolderRootConfig {
                        id: FolderRootId::new(*id).map_err(FolderConfigStoreError::Config)?,
                        root_path: PathBuf::from(unescape_field(path)?),
                        include_rules: Vec::new(),
                        exclude_rules: Vec::new(),
                    });
                }
                ["include", kind, value] => {
                    let Some(root) = current.as_mut() else {
                        return Err(FolderConfigStoreError::InvalidRecord);
                    };
                    root.include_rules
                        .push(FolderRule::from_parts(kind, &unescape_field(value)?)?);
                }
                ["exclude", kind, value] => {
                    let Some(root) = current.as_mut() else {
                        return Err(FolderConfigStoreError::InvalidRecord);
                    };
                    root.exclude_rules
                        .push(FolderRule::from_parts(kind, &unescape_field(value)?)?);
                }
                ["end"] => {
                    let Some(root) = current.take() else {
                        return Err(FolderConfigStoreError::InvalidRecord);
                    };
                    store.add(root.into_config())?;
                }
                _ => return Err(FolderConfigStoreError::InvalidRecord),
            }
        }
        if current.is_some() {
            return Err(FolderConfigStoreError::InvalidRecord);
        }
        Ok(store)
    }
}

struct PendingFolderRootConfig {
    id: FolderRootId,
    root_path: PathBuf,
    include_rules: Vec<FolderRule>,
    exclude_rules: Vec<FolderRule>,
}

impl PendingFolderRootConfig {
    fn into_config(self) -> FolderRootConfig {
        FolderRootConfig::new(self.id, self.root_path)
            .with_include_rules(self.include_rules)
            .with_exclude_rules(self.exclude_rules)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FolderConfigStoreError {
    UnknownFormat,
    InvalidRecord,
    DuplicateRootId,
    Config(FolderConfigError),
}

impl fmt::Display for FolderConfigStoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownFormat => f.write_str("unknown folder root config format"),
            Self::InvalidRecord => f.write_str("invalid folder root config record"),
            Self::DuplicateRootId => f.write_str("duplicate folder root id"),
            Self::Config(source) => write!(f, "{source}"),
        }
    }
}

impl Error for FolderConfigStoreError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FolderRootState {
    Fresh,
    Stale,
    Offline,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FolderScanOptions {
    pub max_entries: usize,
    pub max_depth: usize,
}

impl Default for FolderScanOptions {
    fn default() -> Self {
        Self {
            // The memory budget is the limit in practice.
            max_entries: 20_000_000,
            max_depth: 64,
        }
    }
}

#[derive(Debug, Default)]
pub struct FolderScanCancellation {
    cancelled: AtomicBool,
    foreground: AtomicBool,
    steps: std::sync::atomic::AtomicUsize,
}

impl FolderScanCancellation {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            foreground: AtomicBool::new(false),
            steps: std::sync::atomic::AtomicUsize::new(0),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    pub fn set_foreground_busy(&self, busy: bool) {
        self.foreground.store(busy, Ordering::Relaxed);
    }

    fn check(&self) -> Result<(), FolderScanError> {
        // Back off across all read-ahead workers. Keep making progress even
        // when clients issue a continuous stream of searches.
        if self.foreground.load(Ordering::Relaxed)
            && self
                .steps
                .fetch_add(1, Ordering::Relaxed)
                .is_multiple_of(128)
        {
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        if self.cancelled.load(Ordering::Relaxed) {
            Err(FolderScanError::Cancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FolderScanReport {
    pub root_id: FolderRootId,
    pub root_path: PathBuf,
    pub state: FolderRootState,
    pub documents: FolderRows,
    pub limit_reached: bool,
    pub offline_reason: Option<String>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FolderConfigError {
    InvalidRootId,
    InvalidRule,
}

impl fmt::Display for FolderConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidRootId => f.write_str("invalid folder root id"),
            Self::InvalidRule => f.write_str("invalid folder rule"),
        }
    }
}

impl Error for FolderConfigError {}

#[derive(Debug)]
pub enum FolderScanError {
    Cancelled,
    Io {
        operation: &'static str,
        path: PathBuf,
        source: std::io::Error,
    },
}

impl fmt::Display for FolderScanError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cancelled => f.write_str("folder scan cancelled"),
            Self::Io {
                operation,
                path,
                source,
            } => write!(f, "{operation} failed for {}: {source}", path.display()),
        }
    }
}

impl Error for FolderScanError {}

pub fn scan_folder_root(
    config: &FolderRootConfig,
    options: &FolderScanOptions,
    cancellation: &FolderScanCancellation,
) -> Result<FolderScanReport, FolderScanError> {
    scan_folder_root_with_budget(
        config,
        options,
        cancellation,
        ffinder_query_engine::INDEX_BYTES_BUDGET,
        None,
    )
}

pub fn scan_folder_root_with_budget(
    config: &FolderRootConfig,
    options: &FolderScanOptions,
    cancellation: &FolderScanCancellation,
    remaining_bytes: usize,
    cache_directory: Option<&Path>,
) -> Result<FolderScanReport, FolderScanError> {
    scan_folder_root_observed(
        config,
        options,
        cancellation,
        remaining_bytes,
        cache_directory,
        &mut |_| {},
    )
}

/// Report admitted file metadata before the complete scan is published.
pub fn scan_folder_root_observed(
    config: &FolderRootConfig,
    options: &FolderScanOptions,
    cancellation: &FolderScanCancellation,
    remaining_bytes: usize,
    cache_directory: Option<&Path>,
    on_file: &mut dyn FnMut(&SearchDocument),
) -> Result<FolderScanReport, FolderScanError> {
    // Reading folders mostly waits. More threads than this gain little.
    let threads = std::thread::available_parallelism().map_or(1, |count| count.get() / 2);
    scan_with_threads(
        config,
        options,
        cancellation,
        remaining_bytes,
        cache_directory,
        on_file,
        threads.min(4),
    )
}

fn scan_with_threads(
    config: &FolderRootConfig,
    options: &FolderScanOptions,
    cancellation: &FolderScanCancellation,
    remaining_bytes: usize,
    cache_directory: Option<&Path>,
    on_file: &mut dyn FnMut(&SearchDocument),
    threads: usize,
) -> Result<FolderScanReport, FolderScanError> {
    cancellation.check()?;
    if !config.root_path.exists() {
        return Ok(FolderScanReport {
            root_id: config.id.clone(),
            root_path: config.root_path.clone(),
            state: FolderRootState::Offline,
            documents: FolderRows::default(),
            limit_reached: false,
            offline_reason: Some("folder root is not available".to_owned()),
        });
    }
    if !config.root_path.is_dir() {
        return Ok(FolderScanReport {
            root_id: config.id.clone(),
            root_path: config.root_path.clone(),
            state: FolderRootState::Offline,
            documents: FolderRows::default(),
            limit_reached: false,
            offline_reason: Some("folder root is not a directory".to_owned()),
        });
    }

    let exclusions = folded_exclusions(config);
    let lister = Lister {
        config,
        exclusions: &exclusions,
        cancellation,
        cache_directory,
    };
    let ahead = ReadAhead::new(lister, options.max_depth);
    let mut scanner = FolderScanner {
        on_file,
        lister,
        ahead: (threads > 0).then_some(&ahead),
        options,
        documents: FolderRows::default(),
        limit_reached: false,
        next_item_id: 1,
        budget: remaining_bytes,
        full: false,
        source: Arc::new(SearchResultSource::folder_root(config.id.as_str())),
    };
    std::thread::scope(|scope| {
        let _finish = Finish(&ahead);
        for _ in 0..threads {
            // Without a thread, the scanner reads the folders itself.
            let _ = std::thread::Builder::new().spawn_scoped(scope, || ahead.run());
        }
        scanner.scan_dir(&config.root_path, 0)
    })?;
    Ok(FolderScanReport {
        root_id: config.id.clone(),
        root_path: config.root_path.clone(),
        state: FolderRootState::Stale,
        documents: scanner.documents,
        limit_reached: scanner.limit_reached,
        offline_reason: None,
    })
}

/// Single-code-unit uppercase mapping matching Windows/NTFS name comparison.
fn fold_component(text: &str) -> String {
    text.chars()
        .map(|c| {
            let mut upper = c.to_uppercase();
            match (upper.next(), upper.next()) {
                (Some(one), None) => one,
                _ => c,
            }
        })
        .collect()
}

fn strip_verbatim(text: &str) -> std::borrow::Cow<'_, str> {
    if let Some(rest) = text.strip_prefix("//?/UNC/") {
        std::borrow::Cow::Owned(format!("//{rest}"))
    } else if let Some(rest) = text.strip_prefix("//?/") {
        std::borrow::Cow::Borrowed(rest)
    } else {
        std::borrow::Cow::Borrowed(text)
    }
}

/// Fold exclusion text once per scan, not once per rule per file.
fn folded_exclusions(config: &FolderRootConfig) -> Vec<FolderRule> {
    fold_rules(&config.exclude_rules)
}

fn fold_rules(rules: &[FolderRule]) -> Vec<FolderRule> {
    let mut exclusions = rules.to_vec();
    if cfg!(windows) {
        for rule in &mut exclusions {
            let (FolderRule::Prefix(text)
            | FolderRule::Suffix(text)
            | FolderRule::Name(text)
            | FolderRule::Contains(text)) = rule;
            *text = fold_component(text);
        }
    }
    exclusions
}

/// Parses user-facing exclusion lines (name, relative prefix or `*.ext`).
pub fn parse_exclusions(entries: &[String]) -> Result<Vec<FolderRule>, &'static str> {
    if entries.len() > 128 {
        return Err("Use up to 128 exclusions.");
    }
    let mut rules = Vec::new();
    for entry in entries {
        let value = entry.trim();
        let pattern = value.strip_prefix("*.");
        if value.len() > 512
            || entry.chars().any(char::is_control)
            || value.contains([':', '?', '<', '>', '|', '"'])
            || pattern.unwrap_or(value).contains('*')
            || matches!(value, "." | "..")
        {
            return Err("Use a name, relative path prefix or *.extension.");
        }
        let rule = if let Some(ext) = pattern {
            if ext.is_empty() || ext.contains(['/', '\\']) {
                return Err("Enter an extension such as *.tmp.");
            }
            FolderRule::suffix(format!(".{ext}"))
        } else if value.contains(['/', '\\']) {
            FolderRule::prefix(value)
        } else {
            FolderRule::name(value)
        };
        rules.push(
            rule.map_err(|_| "Invalid exclusion. Use a relative path without .. components.")?,
        );
    }
    Ok(rules)
}

/// Returns true if `candidate` or any folder strictly between `root` and
/// `candidate` (inclusive) matches any of `rules`. Uses single-unit case
/// folding on Windows matching NTFS, strips verbatim `\\?\` prefixes, and
/// matches `FolderRule::Prefix` against the directory name itself as well as
/// its descendants.
#[must_use]
pub fn path_matches_exclusions(root: &Path, candidate: &Path, rules: &[FolderRule]) -> bool {
    if rules.is_empty() {
        return false;
    }
    let root_text = slash_path(root);
    let candidate_text = slash_path(candidate);
    let root_stripped = strip_verbatim(&root_text);
    let cand_stripped = strip_verbatim(&candidate_text);
    let root_parts: Vec<&str> = root_stripped
        .trim_end_matches('/')
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    let cand_parts: Vec<&str> = cand_stripped
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    if cand_parts.len() <= root_parts.len() {
        return false;
    }
    let matches_root = root_parts.iter().zip(&cand_parts).all(|(a, b)| {
        if cfg!(windows) {
            fold_component(a) == fold_component(b)
        } else {
            a == b
        }
    });
    if !matches_root {
        return false;
    }
    let folded = fold_rules(rules);
    let mut prefix = String::new();
    for component in &cand_parts[root_parts.len()..] {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(component);
        let rel = if cfg!(windows) {
            fold_component(&prefix)
        } else {
            prefix.clone()
        };
        let name = if cfg!(windows) {
            fold_component(component)
        } else {
            (*component).to_owned()
        };
        if folded.iter().any(|rule| match rule {
            FolderRule::Prefix(value) => {
                rel.starts_with(value) || rel == value.trim_end_matches('/')
            }
            other => other.matches(&rel, &name),
        }) {
            return true;
        }
    }
    false
}

fn is_excluded(exclusions: &[FolderRule], relative: &str, name: &str) -> bool {
    if exclusions.is_empty() {
        return false;
    }
    if cfg!(windows) {
        let relative = fold_component(relative);
        let name = fold_component(name);
        return exclusions.iter().any(|rule| rule.matches(&relative, &name));
    }
    exclusions.iter().any(|rule| rule.matches(relative, name))
}

/// `None` when the modification time cannot be read.
fn document(
    item_id: ItemId,
    path: &Path,
    name: &str,
    kind: ItemKind,
    metadata: &fs::Metadata,
    source: &Arc<SearchResultSource>,
) -> Option<SearchDocument> {
    let modified = metadata.modified().ok()?;
    let date = DateTime::<Local>::from(modified);
    let seconds = |time: SystemTime| {
        let since = time.duration_since(SystemTime::UNIX_EPOCH).ok()?;
        u32::try_from(since.as_secs()).ok()
    };
    let times = FileTimes {
        modified: seconds(modified).unwrap_or(0),
        created: metadata.created().ok().and_then(seconds).unwrap_or(0),
    };
    let yyyymmdd = date.year() as u32 * 10000 + date.month() * 100 + date.day();
    let size_bytes = if metadata.is_file() {
        metadata.len()
    } else {
        0
    };
    let document = SearchDocument::new_with_source(
        item_id,
        slash_path(path),
        name,
        kind,
        size_bytes,
        yyyymmdd,
        Arc::clone(source),
    );
    Some(document.with_times(times))
}

fn is_cache_directory(dir: &Path, cache: Option<&Path>) -> bool {
    cache.is_some_and(|cache| {
        dir == cache || (cfg!(windows) && dir.as_os_str().eq_ignore_ascii_case(cache.as_os_str()))
    })
}

struct FolderScanner<'a> {
    on_file: &'a mut dyn FnMut(&SearchDocument),
    lister: Lister<'a>,
    /// Single folders are read without extra threads.
    ahead: Option<&'a ReadAhead<'a>>,
    options: &'a FolderScanOptions,
    documents: FolderRows,
    limit_reached: bool,
    next_item_id: u64,
    /// Memory that the index may use for this folder.
    budget: usize,
    full: bool,
    source: Arc<SearchResultSource>,
}

impl FolderScanner<'_> {
    fn scan_dir(&mut self, dir: &Path, depth: usize) -> Result<(), FolderScanError> {
        self.lister.cancellation.check()?;
        if depth > self.options.max_depth {
            self.limit_reached = true;
            return Ok(());
        }
        // Never index the live snapshot files or their staging names.
        if is_cache_directory(dir, self.lister.cache_directory) {
            return Ok(());
        }
        let listing = match self.ahead {
            Some(ahead) => ahead.take(dir, depth)?,
            None => self.lister.list(dir)?,
        };
        self.limit_reached |= listing.incomplete;
        for (at, contents) in listing.order {
            self.lister.cancellation.check()?;
            if self.is_full() {
                self.limit_reached = true;
                return Ok(());
            }
            let Entry {
                path,
                relative,
                name,
                metadata,
            } = &listing.entries[at];
            if contents {
                match self.scan_dir(path, depth + 1) {
                    Err(FolderScanError::Io { .. }) => self.limit_reached = true,
                    other => other?,
                }
                continue;
            }
            let kind = if metadata.is_dir() {
                ItemKind::Directory
            } else if metadata.is_file() {
                ItemKind::File
            } else {
                continue;
            };
            if self.should_include(relative, name) {
                self.push_document(path, name, kind, metadata);
            }
        }
        Ok(())
    }

    fn is_full(&self) -> bool {
        self.full || self.documents.len() >= self.options.max_entries
    }

    fn should_include(&self, relative: &str, name: &str) -> bool {
        let rules = &self.lister.config.include_rules;
        rules.is_empty() || rules.iter().any(|rule| rule.matches(relative, name))
    }

    fn push_document(&mut self, path: &Path, name: &str, kind: ItemKind, metadata: &fs::Metadata) {
        let id = ItemId::new(self.next_item_id);
        let Some(document) = document(id, path, name, kind, metadata, &self.source) else {
            self.limit_reached = true;
            return;
        };
        // More than any path can add, even if all its names are new.
        let most = 256 + 16 * document.path().len();
        if self.documents.bytes() + most > self.budget {
            self.full = true;
            self.limit_reached = true;
            return;
        }
        if kind == ItemKind::File {
            (self.on_file)(&document);
        }
        self.documents.push(&document);
        self.next_item_id += 1;
    }
}

fn normalize_rule_path(value: String) -> Result<String, FolderConfigError> {
    let value = value.replace('\\', "/");
    let value = value.trim_end_matches('/').to_owned();
    if value.is_empty()
        || value.contains('\0')
        || value.starts_with('/')
        || value
            .split('/')
            .any(|component| matches!(component, "" | "." | ".."))
    {
        return Err(FolderConfigError::InvalidRule);
    }
    Ok(format!("{value}/"))
}

fn escape_field(value: &str) -> String {
    value
        .replace('%', "%25")
        .replace('\t', "%09")
        .replace('\n', "%0A")
        .replace('\r', "%0D")
}

fn unescape_field(value: &str) -> Result<String, FolderConfigStoreError> {
    let mut output = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '%' {
            output.push(ch);
            continue;
        }
        let Some(first) = chars.next() else {
            return Err(FolderConfigStoreError::InvalidRecord);
        };
        let Some(second) = chars.next() else {
            return Err(FolderConfigStoreError::InvalidRecord);
        };
        match (first, second) {
            ('2', '5') => output.push('%'),
            ('0', '9') => output.push('\t'),
            ('0', 'A') => output.push('\n'),
            ('0', 'D') => output.push('\r'),
            _ => return Err(FolderConfigStoreError::InvalidRecord),
        }
    }
    Ok(output)
}

fn relative_slash_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect::<Vec<_>>()
        .join("/")
}

fn slash_path(path: &Path) -> String {
    // Preserve drive and UNC prefixes. Joining components inserts extra
    // separators around the standalone Windows RootDir component.
    path.to_string_lossy()
        .replace(std::path::MAIN_SEPARATOR, "/")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn threads_do_not_change_the_result_of_a_scan() {
        let dir = tempfile::tempdir().unwrap();
        for a in 0..12 {
            for b in ["x", "x-1", "X2", "skip", "deep/er/still"] {
                let folder = dir.path().join(format!("d{a}/{b}"));
                fs::create_dir_all(&folder).unwrap();
                for file in 0..a {
                    fs::write(folder.join(format!("f{file}.txt")), "x").unwrap();
                }
            }
        }
        let config = FolderRootConfig::new(FolderRootId::new("r").unwrap(), dir.path().into())
            .with_exclude_rules(vec![FolderRule::name("skip").unwrap()]);
        let budget = ffinder_query_engine::INDEX_BYTES_BUDGET;
        for (max_entries, max_depth) in [(10_000, 64), (10_000, 2), (100, 64)] {
            let options = FolderScanOptions {
                max_entries,
                max_depth,
            };
            let stop = FolderScanCancellation::new();
            let scan = |threads| {
                let ignore = &mut |_: &SearchDocument| {};
                scan_with_threads(&config, &options, &stop, budget, None, ignore, threads).unwrap()
            };
            let mut expected = scan(0);
            assert!(expected.documents.len() >= 100);
            assert_eq!(
                expected.limit_reached,
                (max_entries, max_depth) != (10_000, 64)
            );
            for _ in 0..20 {
                let found = scan(4);
                if found != expected {
                    // Windows can list the new time of a folder late.
                    expected = scan(0);
                }
                assert_eq!(found, expected);
            }
        }
        let stop = FolderScanCancellation::new();
        let options = FolderScanOptions::default();
        let cancel = &mut |_: &SearchDocument| stop.cancel();
        let result = scan_with_threads(&config, &options, &stop, budget, None, cancel, 4);
        assert!(matches!(result, Err(FolderScanError::Cancelled)));
    }
}
