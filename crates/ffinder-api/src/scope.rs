//! Policy limits, authoritative Windows path containment, and BiDi/control
//! escaping shared by FFinder's read-only API facade and MCP server.

use serde::{Deserialize, Serialize};
use std::path::Path;

pub const DEFAULT_SEARCH_LIMIT: usize = 50;
pub const DEFAULT_MAX_SEARCH_LIMIT: usize = 100;
pub const MAX_SEARCH_LIMIT_CEILING: usize = 500;
pub const MAX_SCOPE_SCAN_PAGES: usize = 10;
pub const SCOPE_RAW_PAGE_SIZE: usize = 200;

pub const DEFAULT_MAX_CONTENT_CANDIDATES: usize = 200;
pub const MAX_CONTENT_CANDIDATES_CEILING: usize = 500;
pub const DEFAULT_MAX_CONTENT_HITS: usize = 100;
pub const MAX_CONTENT_HITS_CEILING: usize = 250;
pub const MAX_NEEDLE_BYTES: usize = 256;
pub const DEFAULT_MAX_PLAIN_FILE_BYTES: u64 = 4 * 1024 * 1024;
pub const MAX_PLAIN_FILE_BYTES_CEILING: u64 = 32 * 1024 * 1024;
pub const MAX_DOC_FILE_BYTES: u64 = 8 * 1024 * 1024;
pub const DEFAULT_MAX_CONTENT_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
pub const DEFAULT_MAX_SNIPPET_CHARS: usize = 240;

pub const DEFAULT_ARCHIVE_LIMIT: usize = 200;
pub const DEFAULT_MAX_ARCHIVE_ENTRIES: usize = 500;
pub const MAX_ARCHIVE_ENTRIES_CEILING: usize = 4_096;

pub const MAX_TAG_RESULT_LIMIT: usize = 500;

/// Strict read-only policy applied to every API/MCP request.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct ApiPolicy {
    pub allowed_roots: Vec<String>,
    pub allow_content: bool,
    pub allow_archives: bool,
    pub allow_tags: bool,
    pub max_search_limit: usize,
    pub max_content_candidates: usize,
    pub max_content_hits: usize,
    pub max_plain_file_bytes: u64,
    pub max_doc_file_bytes: u64,
    pub max_content_total_bytes: u64,
    pub max_snippet_chars: usize,
    pub max_archive_entries: usize,
}

impl Default for ApiPolicy {
    fn default() -> Self {
        Self {
            allowed_roots: Vec::new(),
            allow_content: false,
            allow_archives: false,
            allow_tags: false,
            max_search_limit: DEFAULT_MAX_SEARCH_LIMIT,
            max_content_candidates: DEFAULT_MAX_CONTENT_CANDIDATES,
            max_content_hits: DEFAULT_MAX_CONTENT_HITS,
            max_plain_file_bytes: DEFAULT_MAX_PLAIN_FILE_BYTES,
            max_doc_file_bytes: MAX_DOC_FILE_BYTES,
            max_content_total_bytes: DEFAULT_MAX_CONTENT_TOTAL_BYTES,
            max_snippet_chars: DEFAULT_MAX_SNIPPET_CHARS,
            max_archive_entries: DEFAULT_MAX_ARCHIVE_ENTRIES,
        }
    }
}

impl ApiPolicy {
    /// Returns effective hard-clamped search page limit.
    #[must_use]
    pub fn effective_search_limit(&self, requested: Option<usize>) -> usize {
        let cap = self.max_search_limit.clamp(1, MAX_SEARCH_LIMIT_CEILING);
        requested.unwrap_or(DEFAULT_SEARCH_LIMIT).clamp(1, cap)
    }

    /// Returns effective hard-clamped content candidate limit.
    #[must_use]
    pub fn effective_content_candidates(&self, requested: Option<usize>) -> usize {
        let cap = self
            .max_content_candidates
            .clamp(1, MAX_CONTENT_CANDIDATES_CEILING);
        requested.unwrap_or(cap).clamp(1, cap)
    }

    /// Returns effective hard-clamped content hit limit.
    #[must_use]
    pub fn effective_content_hits(&self, requested: Option<usize>) -> usize {
        let cap = self.max_content_hits.clamp(1, MAX_CONTENT_HITS_CEILING);
        requested.unwrap_or(cap).clamp(1, cap)
    }

    /// Returns effective hard-clamped archive listing page limit.
    #[must_use]
    pub fn effective_archive_limit(&self, requested: Option<usize>) -> usize {
        let cap = self
            .max_archive_entries
            .clamp(1, MAX_ARCHIVE_ENTRIES_CEILING);
        requested
            .unwrap_or(DEFAULT_ARCHIVE_LIMIT.min(cap))
            .clamp(1, cap)
    }

    /// Returns `true` when `path` is a clean local absolute path and lies within
    /// at least one configured `allowed_root` (or all clean local paths when no
    /// `--root` restriction is configured).
    #[must_use]
    pub fn path_allowed(&self, path: &str) -> bool {
        let Ok(clean) = normalize_local_root(path) else {
            return false;
        };
        if self.allowed_roots.is_empty() {
            return true;
        }
        self.allowed_roots
            .iter()
            .any(|root| path_within_root(&clean, root))
    }

    /// Returns `true` when an indexed folder root overlaps at least one allowed
    /// root (either contained inside it or enclosing it), or always when unscoped.
    #[must_use]
    pub fn root_overlaps_scope(&self, root_path: &str) -> bool {
        let Ok(clean) = normalize_local_root(root_path) else {
            return false;
        };
        if self.allowed_roots.is_empty() {
            return true;
        }
        self.allowed_roots
            .iter()
            .any(|allowed| path_within_root(&clean, allowed) || path_within_root(allowed, &clean))
    }
}

/// Validates and normalizes a local Windows drive path (`C:\...`). Rejects
/// empty paths, relative paths, UNC paths (`\\`), `/` separators, `..` / `.`
/// components, NUL/control characters, and alternate data stream colons.
/// Trims trailing `\` except for drive roots like `C:\`.
pub fn normalize_local_root(raw: &str) -> Result<String, String> {
    if raw.is_empty() {
        return Err("Path must not be empty.".into());
    }
    if raw.starts_with(r"\\") {
        return Err("UNC and device paths are not supported.".into());
    }
    if raw.contains('/') {
        return Err("Use backslash separators for local Windows paths.".into());
    }
    if raw.chars().any(char::is_control) {
        return Err("Path must not contain control characters.".into());
    }
    let bytes = raw.as_bytes();
    if bytes.len() < 3
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || bytes[2] != b'\\'
        || raw[2..].contains(':')
    {
        return Err("Path must be a local absolute drive path like C:\\Projects.".into());
    }
    if raw.encode_utf16().count() > 259 {
        return Err("Path exceeds 259 UTF-16 code units.".into());
    }
    let mut parts = Vec::new();
    if raw.len() > 3 {
        for seg in raw[3..].split('\\') {
            if seg.is_empty() {
                continue;
            }
            if seg == "." || seg == ".." {
                return Err("Path must not contain '.' or '..' segments.".into());
            }
            parts.push(seg);
        }
    }
    if parts.is_empty() {
        Ok(format!("{}:\\", bytes[0].to_ascii_uppercase() as char))
    } else {
        Ok(format!(
            "{}:\\{}",
            bytes[0].to_ascii_uppercase() as char,
            parts.join("\\")
        ))
    }
}

/// Uppercase case-folding matching Windows path comparison rules.
#[must_use]
pub fn fold_windows_path(path: &str) -> String {
    path.to_uppercase()
}

/// Returns `true` strictly when `path` equals `normalized_root` or is nested
/// inside it on a directory-separator boundary (`C:\Proj` never matches
/// `C:\Projects`).
#[must_use]
pub fn path_within_root(path: &str, normalized_root: &str) -> bool {
    let Ok(clean_path) = normalize_local_root(path) else {
        return false;
    };
    let Ok(clean_root) = normalize_local_root(normalized_root) else {
        return false;
    };
    let fp = fold_windows_path(&clean_path);
    let fr = fold_windows_path(&clean_root);
    if fp == fr {
        return true;
    }
    if fr.ends_with('\\') {
        fp.starts_with(&fr)
    } else {
        fp.strip_prefix(&fr)
            .is_some_and(|rest| rest.starts_with('\\'))
    }
}

/// Visibly escapes BiDi override/isolate characters and ASCII/Unicode control
/// characters (preserving `\t`) so untrusted filenames, archive members, and
/// snippets cannot spoof text direction or terminal formatting.
#[must_use]
pub fn escape_display(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        let is_bidi = matches!(
            ch,
            '\u{061C}'
                | '\u{200E}'
                | '\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2066}'..='\u{2069}'
        );
        if is_bidi || (ch.is_control() && ch != '\t') {
            out.push_str(&format!("\\u{{{:X}}}", ch as u32));
        } else {
            out.push(ch);
        }
    }
    out
}

/// Extracts lowercase file extension without leading dot.
#[must_use]
pub fn extension_lower(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default()
}
