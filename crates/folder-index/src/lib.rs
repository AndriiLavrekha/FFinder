//! Folder indexing fallback boundaries for FFinder.

use std::cell::Cell;
use std::error::Error;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

use ffinder_core_model::{ItemId, ItemKind};
use ffinder_query_engine::{SearchDocument, SearchResultSource};

const FALLBACK_MODIFIED_YYYYMMDD: u32 = 19700101;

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
}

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
            max_entries: 100_000,
            max_depth: 64,
        }
    }
}

#[derive(Debug, Default)]
pub struct FolderScanCancellation {
    cancelled: Cell<bool>,
}

impl FolderScanCancellation {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            cancelled: Cell::new(false),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.set(true);
    }

    fn check(&self) -> Result<(), FolderScanError> {
        if self.cancelled.get() {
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
    pub documents: Vec<SearchDocument>,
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
    cancellation.check()?;
    if !config.root_path.exists() {
        return Ok(FolderScanReport {
            root_id: config.id.clone(),
            root_path: config.root_path.clone(),
            state: FolderRootState::Offline,
            documents: Vec::new(),
            limit_reached: false,
            offline_reason: Some("folder root is not available".to_owned()),
        });
    }
    if !config.root_path.is_dir() {
        return Ok(FolderScanReport {
            root_id: config.id.clone(),
            root_path: config.root_path.clone(),
            state: FolderRootState::Offline,
            documents: Vec::new(),
            limit_reached: false,
            offline_reason: Some("folder root is not a directory".to_owned()),
        });
    }

    let mut scanner = FolderScanner {
        config,
        options,
        cancellation,
        documents: Vec::new(),
        limit_reached: false,
        next_item_id: 1,
    };
    scanner.scan_dir(&config.root_path, 0)?;
    Ok(FolderScanReport {
        root_id: config.id.clone(),
        root_path: config.root_path.clone(),
        state: FolderRootState::Stale,
        documents: scanner.documents,
        limit_reached: scanner.limit_reached,
        offline_reason: None,
    })
}

struct FolderScanner<'a> {
    config: &'a FolderRootConfig,
    options: &'a FolderScanOptions,
    cancellation: &'a FolderScanCancellation,
    documents: Vec<SearchDocument>,
    limit_reached: bool,
    next_item_id: u64,
}

impl FolderScanner<'_> {
    fn scan_dir(&mut self, dir: &Path, depth: usize) -> Result<(), FolderScanError> {
        self.cancellation.check()?;
        if self.limit_reached || depth > self.options.max_depth {
            return Ok(());
        }
        let entries = fs::read_dir(dir).map_err(|source| FolderScanError::Io {
            operation: "read_dir",
            path: dir.to_path_buf(),
            source,
        })?;
        for entry in entries {
            self.cancellation.check()?;
            if self.documents.len() >= self.options.max_entries {
                self.limit_reached = true;
                return Ok(());
            }
            let entry = entry.map_err(|source| FolderScanError::Io {
                operation: "read_dir_entry",
                path: dir.to_path_buf(),
                source,
            })?;
            let path = entry.path();
            let relative = relative_slash_path(self.config.root_path(), &path);
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_owned();
            if self.is_excluded(&relative, &name) {
                continue;
            }
            let metadata = entry.metadata().map_err(|source| FolderScanError::Io {
                operation: "metadata",
                path: path.clone(),
                source,
            })?;
            if metadata.is_dir() {
                if self.should_include(&relative, &name) {
                    self.push_document(&path, &name, ItemKind::Directory, 0);
                }
                self.scan_dir(&path, depth + 1)?;
            } else if metadata.is_file() && self.should_include(&relative, &name) {
                self.push_document(&path, &name, ItemKind::File, metadata.len());
            }
        }
        Ok(())
    }

    fn should_include(&self, relative: &str, name: &str) -> bool {
        self.config.include_rules.is_empty()
            || self
                .config
                .include_rules
                .iter()
                .any(|rule| rule.matches(relative, name))
    }

    fn is_excluded(&self, relative: &str, name: &str) -> bool {
        self.config
            .exclude_rules
            .iter()
            .any(|rule| rule.matches(relative, name))
    }

    fn push_document(&mut self, path: &Path, name: &str, kind: ItemKind, size_bytes: u64) {
        self.documents.push(SearchDocument::new_with_source(
            ItemId::new(self.next_item_id),
            slash_path(path),
            name,
            kind,
            size_bytes,
            FALLBACK_MODIFIED_YYYYMMDD,
            SearchResultSource::folder_root(self.config.id.as_str()),
        ));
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

fn relative_slash_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect::<Vec<_>>()
        .join("/")
}

fn slash_path(path: &Path) -> String {
    path.components()
        .filter_map(|component| component.as_os_str().to_str())
        .collect::<Vec<_>>()
        .join("/")
}
