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
    /// True when the file content, a line, or odd-byte UTF-16 was truncated.
    pub content_truncated: bool,
    /// True when scanning stopped because `max_hits` was reached.
    pub hit_limit_reached: bool,
    /// True when a NUL byte indicated binary content (still counted in `bytes_read`).
    pub binary_skipped: bool,
}

/// Finds the starting character offset of `needle` inside `line` without
/// conflating `.to_lowercase()` byte shifts or `escape_display()` expansion.
fn find_match_char_pos(line: &str, needle: &str, case_sensitive: bool) -> Option<usize> {
    if case_sensitive {
        let byte_pos = line.find(needle)?;
        return Some(line[..byte_pos].chars().count());
    }
    let needle_low: Vec<char> = needle.chars().flat_map(char::to_lowercase).collect();
    if needle_low.is_empty() {
        return None;
    }
    let mut lowered = Vec::new();
    let mut char_origins = Vec::new();
    for (orig_idx, ch) in line.chars().enumerate() {
        for lc in ch.to_lowercase() {
            lowered.push(lc);
            char_origins.push(orig_idx);
        }
    }
    if lowered.len() < needle_low.len() {
        return None;
    }
    lowered
        .windows(needle_low.len())
        .position(|w| w == needle_low.as_slice())
        .map(|pos| char_origins[pos])
}

fn bounded_snippet(line: &str, match_char_pos: usize, max_chars: usize) -> String {
    let trimmed = line.trim_end_matches('\r');
    let mut escaped_chars = Vec::new();
    let mut escaped_match_pos = 0usize;
    for (idx, ch) in trimmed.chars().enumerate() {
        if idx == match_char_pos {
            escaped_match_pos = escaped_chars.len();
        }
        let esc = escape_display(&ch.to_string());
        escaped_chars.extend(esc.chars());
    }
    if escaped_chars.len() <= max_chars || max_chars == 0 {
        return escaped_chars.into_iter().collect();
    }
    let half = max_chars / 2;
    let start = escaped_match_pos
        .saturating_sub(half)
        .min(escaped_chars.len() - max_chars);
    escaped_chars[start..start + max_chars].iter().collect()
}

/// Scans a plain-text reader incrementally for a literal `needle`, supporting
/// UTF-8 and BOM-marked UTF-16 LE/BE while capping bytes, line length, hits,
/// and snippet length. Always accounts read bytes, including binary skips.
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
    let mut content_truncated = false;
    if raw.len() as u64 > max_bytes {
        raw.truncate(max_bytes as usize);
        content_truncated = true;
    }
    let bytes_read = raw.len() as u64;
    let Some((decoded, odd_utf16)) = decode_text(&raw) else {
        return Ok(PlainScanOutcome {
            bytes_read,
            hits: Vec::new(),
            content_truncated,
            hit_limit_reached: false,
            binary_skipped: true,
        });
    };
    content_truncated |= odd_utf16;
    let (hits, line_trunc, hit_limit_reached) = scan_text_lines(
        &decoded,
        needle,
        case_sensitive,
        max_hits,
        max_snippet_chars,
    );
    Ok(PlainScanOutcome {
        bytes_read,
        hits,
        content_truncated: content_truncated || line_trunc,
        hit_limit_reached,
        binary_skipped: false,
    })
}

fn decode_text(raw: &[u8]) -> Option<(String, bool)> {
    if let Some(rest) = raw.strip_prefix(&[0xFF, 0xFE]) {
        Some(decode_utf16(rest, true))
    } else if let Some(rest) = raw.strip_prefix(&[0xFE, 0xFF]) {
        Some(decode_utf16(rest, false))
    } else {
        let slice = raw.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(raw);
        if slice.contains(&0) {
            return None;
        }
        Some((String::from_utf8_lossy(slice).into_owned(), false))
    }
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> (String, bool) {
    let odd = !bytes.len().is_multiple_of(2);
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for pair in bytes.chunks_exact(2) {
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
    (out, odd)
}

fn scan_text_lines(
    text: &str,
    needle: &str,
    case_sensitive: bool,
    max_hits: usize,
    max_snippet_chars: usize,
) -> (Vec<(usize, String)>, bool, bool) {
    let mut hits = Vec::new();
    let mut line_truncated = false;
    let mut hit_limit_reached = false;
    for (idx, line) in text.split('\n').enumerate() {
        let bounded_line = if line.len() > MAX_LINE_BYTES {
            line_truncated = true;
            floor_utf8_slice(line, MAX_LINE_BYTES)
        } else {
            line
        };
        if let Some(char_pos) = find_match_char_pos(bounded_line, needle, case_sensitive) {
            if hits.len() >= max_hits {
                hit_limit_reached = true;
                break;
            }
            hits.push((
                idx + 1,
                bounded_snippet(bounded_line, char_pos, max_snippet_chars),
            ));
        }
    }
    (hits, line_truncated, hit_limit_reached)
}

fn floor_utf8_slice(s: &str, max_bytes: usize) -> &str {
    let mut end = max_bytes.min(s.len());
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Scans extracted document text for literal matches, returning `(hits, truncated)`.
#[must_use]
pub fn search_extracted_text(
    text: &str,
    needle: &str,
    case_sensitive: bool,
    max_hits: usize,
    max_snippet_chars: usize,
) -> (Vec<(usize, String)>, bool) {
    let (hits, line_trunc, hit_trunc) =
        scan_text_lines(text, needle, case_sensitive, max_hits, max_snippet_chars);
    (hits, line_trunc || hit_trunc)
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
