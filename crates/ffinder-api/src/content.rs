//! Bounded literal text scanning for plain-text streams (UTF-8 and
//! BOM-marked UTF-16 LE/BE) and extracted document text.

use crate::scope::{escape_display, extension_lower};
use std::io::Read;

pub const MAX_LINE_BYTES: usize = 256 * 1024;
const CHUNK_BYTES: usize = 64 * 1024;

const PLAIN_EXTS: &[&str] = &[
    "txt",
    "md",
    "markdown",
    "log",
    "csv",
    "tsv",
    "json",
    "jsonl",
    "toml",
    "yaml",
    "yml",
    "ini",
    "cfg",
    "conf",
    "xml",
    "html",
    "htm",
    "css",
    "js",
    "ts",
    "tsx",
    "jsx",
    "rs",
    "py",
    "go",
    "c",
    "h",
    "cpp",
    "hpp",
    "cs",
    "java",
    "kt",
    "swift",
    "rb",
    "php",
    "sql",
    "sh",
    "ps1",
    "bat",
    "cmd",
    "tex",
    "rst",
    "env",
    "gitignore",
    "editorconfig",
    "diff",
    "patch",
    "svg",
];

const DOC_EXTS: &[&str] = &["pdf", "docx", "pptx", "xlsx", "odt", "ods", "odp"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CandidateKind {
    PlainText,
    Document,
    Unsupported,
}

#[must_use]
pub fn classify_extension(path: &str) -> CandidateKind {
    let ext = extension_lower(path);
    if DOC_EXTS.contains(&ext.as_str()) {
        CandidateKind::Document
    } else if PLAIN_EXTS.contains(&ext.as_str()) {
        CandidateKind::PlainText
    } else {
        CandidateKind::Unsupported
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PlainScanOutcome {
    pub bytes_read: u64,
    pub hits: Vec<(usize, String)>,
    pub truncated: bool,
}

fn find_literal(haystack: &str, needle: &str, case_sensitive: bool) -> Option<usize> {
    if case_sensitive {
        haystack.find(needle)
    } else {
        let lower_hay = haystack.to_lowercase();
        let lower_needle = needle.to_lowercase();
        lower_hay.find(&lower_needle)
    }
}

fn bounded_snippet(line: &str, match_byte: usize, max_chars: usize) -> String {
    let cleaned = escape_display(line.trim_end_matches('\r'));
    let char_count = cleaned.chars().count();
    if char_count <= max_chars || max_chars == 0 {
        return cleaned;
    }
    let approx_char_pos = cleaned
        .char_indices()
        .take_while(|(i, _)| *i < match_byte)
        .count();
    let half = max_chars / 2;
    let start = approx_char_pos
        .saturating_sub(half)
        .min(char_count - max_chars);
    cleaned.chars().skip(start).take(max_chars).collect()
}

/// Scans a plain-text reader incrementally for a literal `needle`, supporting
/// UTF-8 and BOM-marked UTF-16 LE/BE while capping bytes, line length, hits,
/// and snippet length.
pub fn search_plain_reader<R: Read>(
    mut reader: R,
    needle: &str,
    case_sensitive: bool,
    max_bytes: u64,
    max_hits: usize,
    max_snippet_chars: usize,
) -> Result<PlainScanOutcome, String> {
    let mut raw = Vec::new();
    let limit = max_bytes.saturating_add(1);
    (&mut reader)
        .take(limit)
        .read_to_end(&mut raw)
        .map_err(|_| "Could not read file contents.".to_owned())?;
    let mut truncated = false;
    if raw.len() as u64 > max_bytes {
        raw.truncate(max_bytes as usize);
        truncated = true;
    }
    let bytes_read = raw.len() as u64;
    let decoded = decode_text(&raw)?;
    let (hits, hit_trunc) = scan_text_lines(
        &decoded,
        needle,
        case_sensitive,
        max_hits,
        max_snippet_chars,
    );
    Ok(PlainScanOutcome {
        bytes_read,
        hits,
        truncated: truncated || hit_trunc,
    })
}

fn decode_text(raw: &[u8]) -> Result<String, String> {
    if raw.starts_with(&[0xFF, 0xFE]) {
        decode_utf16(&raw[2..], true)
    } else if raw.starts_with(&[0xFE, 0xFF]) {
        decode_utf16(&raw[2..], false)
    } else {
        let slice = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
        if slice.contains(&0) {
            return Err("Binary file content skipped.".into());
        }
        Ok(String::from_utf8_lossy(slice).into_owned())
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> Result<String, String> {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    let mut chunks = bytes.chunks_exact(2);
    for pair in &mut chunks {
        let u = if little_endian {
            u16::from_le_bytes([pair[0], pair[1]])
        } else {
            u16::from_be_bytes([pair[0], pair[1]])
        };
        units.push(u);
    }
    let mut out = String::with_capacity(units.len());
    for res in std::char::decode_utf16(units) {
        out.push(res.unwrap_or('\u{FFFD}'));
    }
    Ok(out)
}

fn scan_text_lines(
    text: &str,
    needle: &str,
    case_sensitive: bool,
    max_hits: usize,
    max_snippet_chars: usize,
) -> (Vec<(usize, String)>, bool) {
    let mut hits = Vec::new();
    let mut truncated = false;
    for (idx, line) in text.split('\n').enumerate() {
        let bounded_line = if line.len() > MAX_LINE_BYTES {
            truncated = true;
            floor_utf8_slice(line, MAX_LINE_BYTES)
        } else {
            line
        };
        if let Some(pos) = find_literal(bounded_line, needle, case_sensitive) {
            if hits.len() >= max_hits {
                truncated = true;
                break;
            }
            hits.push((
                idx + 1,
                bounded_snippet(bounded_line, pos, max_snippet_chars),
            ));
        }
    }
    (hits, truncated)
}

fn floor_utf8_slice(s: &str, max_bytes: usize) -> &str {
    let mut end = max_bytes.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Scans extracted document text for literal matches, returning `(line, snippet)`.
#[must_use]
pub fn search_extracted_text(
    text: &str,
    needle: &str,
    case_sensitive: bool,
    max_hits: usize,
    max_snippet_chars: usize,
) -> (Vec<(usize, String)>, bool) {
    scan_text_lines(text, needle, case_sensitive, max_hits, max_snippet_chars)
}

/// Reads chunks up to `max_bytes` from `reader` into a bounded buffer.
pub fn read_bounded_bytes<R: Read>(mut reader: R, max_bytes: u64) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut buf = [0u8; CHUNK_BYTES];
    loop {
        let n = reader
            .read(&mut buf)
            .map_err(|_| "Could not read file contents.".to_owned())?;
        if n == 0 {
            break;
        }
        if (out.len() as u64).saturating_add(n as u64) > max_bytes {
            return Err("File exceeds the configured size limit.".into());
        }
        out.extend_from_slice(&buf[..n]);
    }
    Ok(out)
}
