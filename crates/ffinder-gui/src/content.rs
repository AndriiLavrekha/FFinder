//! On-demand, explicit-start literal content search (ADR 0013, ADR 0015).
//!
//! Plain text files are streamed incrementally in UTF-8 or BOM-marked UTF-16
//! LE/BE (max 2 concurrent readers sharing a single 1 GiB job budget, 32 MiB
//! per file, 10,000 candidates, 1,000 hits, 4 KiB snippets). Untrusted
//! documents (`pdf`, `docx`, `pptx`, `xlsx`, `odt`, `ods`, `odp`) are routed
//! exclusively through [`FileActions::extract_document`].
//!
//! No background indexing, no regex execution, and zero persistence of queries,
//! document text, or snippets.

use super::theme::{self, icon};
use super::*;
use std::collections::{BTreeMap, HashSet};
use std::io::Read;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::Duration;

pub(super) const MAX_PLAIN_FILE_BYTES: u64 = 32 * 1024 * 1024;
pub(super) const MAX_DOC_FILE_BYTES: u64 = 8 * 1024 * 1024;
pub(super) const MAX_JOB_BYTES: u64 = 1024 * 1024 * 1024;
pub(super) const MAX_CANDIDATES: usize = 10_000;
pub(super) const MAX_HITS: usize = 1_000;
pub(super) const MAX_SNIPPET_BYTES: usize = 4 * 1024;
const MAX_LINE_BYTES: usize = 256 * 1024;
const STREAM_CHUNK_BYTES: usize = 64 * 1024;
const MAX_PLAIN_READERS: usize = 2;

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

pub(super) fn classify_extension(path: &str) -> CandidateKind {
    let ext = Path::new(path)
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase();
    if DOC_EXTS.contains(&ext.as_str()) {
        CandidateKind::Document
    } else if PLAIN_EXTS.contains(&ext.as_str()) {
        CandidateKind::PlainText
    } else {
        CandidateKind::Unsupported
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum CandidateKind {
    PlainText,
    Document,
    Unsupported,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ManifestItem {
    pub path: String,
    pub stamp: FileStamp,
    pub kind: CandidateKind,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct ScanManifest {
    pub eligible: Vec<ManifestItem>,
    pub skipped: BTreeMap<&'static str, usize>,
    pub approx_bytes: u64,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct ContentHit {
    pub path: String,
    pub stamp: FileStamp,
    /// 1-based line number (within file or extracted fragment).
    pub line: usize,
    pub snippet: String,
    /// Highlight byte range inside `snippet`.
    pub highlight: (usize, usize),
    pub part_label: Option<String>,
    pub complete: bool,
    pub excerpt_truncated: bool,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct ScanReport {
    pub hits: Vec<ContentHit>,
    pub reasons: BTreeMap<&'static str, usize>,
    pub scanned_files: usize,
    pub unscanned_files: usize,
    pub bytes_read: u64,
    pub hit_limit_reached: bool,
    pub budget_reached: bool,
    pub cancelled: bool,
}

impl ScanReport {
    fn bump(&mut self, reason: &'static str) {
        *self.reasons.entry(reason).or_insert(0) += 1;
    }

    fn merge(&mut self, other: ScanReport) {
        self.hits.extend(other.hits);
        for (k, v) in other.reasons {
            *self.reasons.entry(k).or_insert(0) += v;
        }
        self.scanned_files += other.scanned_files;
        self.unscanned_files += other.unscanned_files;
        self.bytes_read = self.bytes_read.saturating_add(other.bytes_read);
        self.hit_limit_reached |= other.hit_limit_reached;
        self.budget_reached |= other.budget_reached;
        self.cancelled |= other.cancelled;
    }
}

/// Inspects metadata ONLY (never reads file contents) to build a reviewed scan manifest.
pub(super) fn build_manifest(
    host: &dyn FileActions,
    paths: &[String],
    cancel: &AtomicBool,
) -> ScanManifest {
    let mut manifest = ScanManifest::default();
    let mut seen = HashSet::new();
    for raw in paths {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if manifest.eligible.len() >= MAX_CANDIDATES {
            *manifest
                .skipped
                .entry("Candidate limit (10,000)")
                .or_insert(0) += 1;
            continue;
        }
        let path = windows_path(raw);
        if !seen.insert(fold_name(&path)) {
            continue;
        }
        let kind = classify_extension(&path);
        if kind == CandidateKind::Unsupported {
            *manifest.skipped.entry("Unsupported type").or_insert(0) += 1;
            continue;
        }
        let stamp = match host.inspect(&path) {
            Ok(s) => s,
            Err(_) => {
                *manifest
                    .skipped
                    .entry("Missing or inaccessible")
                    .or_insert(0) += 1;
                continue;
            }
        };
        if stamp.directory {
            *manifest.skipped.entry("Folder").or_insert(0) += 1;
            continue;
        }
        let cap = match kind {
            CandidateKind::PlainText => MAX_PLAIN_FILE_BYTES,
            CandidateKind::Document => MAX_DOC_FILE_BYTES,
            CandidateKind::Unsupported => 0,
        };
        if stamp.size > cap {
            *manifest.skipped.entry("Too large").or_insert(0) += 1;
            continue;
        }
        manifest.approx_bytes = manifest.approx_bytes.saturating_add(stamp.size);
        manifest.eligible.push(ManifestItem { path, stamp, kind });
    }
    manifest
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Encoding {
    Unknown,
    Utf8,
    Utf16Le,
    Utf16Be,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum DecodeError {
    Binary,
    GiantLine,
}

/// Searches a single decoded line for a literal `needle`, returning the source
/// UTF-8 byte range of the first match (handling Unicode lowercase expansion
/// in case-insensitive mode).
pub(super) fn find_literal_in_line(
    line: &str,
    needle: &str,
    case_sensitive: bool,
) -> Option<(usize, usize)> {
    if needle.is_empty() {
        return None;
    }
    if case_sensitive {
        return line.find(needle).map(|start| (start, start + needle.len()));
    }
    let needle_folded: String = needle.chars().flat_map(char::to_lowercase).collect();
    if needle_folded.is_empty() {
        return None;
    }
    let mut folded = String::with_capacity(line.len());
    // One `(orig_start, orig_end)` pair per UTF-8 byte of `folded`.
    let mut map: Vec<(usize, usize)> = Vec::with_capacity(line.len());
    for (orig_start, ch) in line.char_indices() {
        let orig_end = orig_start + ch.len_utf8();
        for lower in ch.to_lowercase() {
            for _ in 0..lower.len_utf8() {
                map.push((orig_start, orig_end));
            }
            folded.push(lower);
        }
    }
    let pos = folded.find(&needle_folded)?;
    let end_idx = pos + needle_folded.len();
    let start_byte = map.get(pos)?.0;
    let end_byte = map.get(end_idx.checked_sub(1)?)?.1;
    Some((start_byte, end_byte))
}

fn bounded_snippet(line: &str, hl: (usize, usize)) -> (String, (usize, usize)) {
    if line.len() <= MAX_SNIPPET_BYTES {
        return (line.to_owned(), hl);
    }
    let half = MAX_SNIPPET_BYTES / 2;
    let mut start = hl.0.saturating_sub(half);
    while start > 0 && !line.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (start + MAX_SNIPPET_BYTES).min(line.len());
    while end > start && !line.is_char_boundary(end) {
        end -= 1;
    }
    let slice = &line[start..end];
    let rel_start = hl.0.saturating_sub(start).min(slice.len());
    let rel_end = hl.1.saturating_sub(start).min(slice.len());
    (slice.to_owned(), (rel_start, rel_end))
}

type LineHit = (usize, String, (usize, usize));
type StreamScanResult = Result<(Vec<LineHit>, u64, bool), (&'static str, u64)>;

struct LineScanner<'a> {
    needle: &'a str,
    case_sensitive: bool,
    line_no: usize,
    pending_cr: bool,
    buf: String,
    giant_line: bool,
    hits: Vec<LineHit>,
    max_hits: usize,
}

impl<'a> LineScanner<'a> {
    fn new(needle: &'a str, case_sensitive: bool, max_hits: usize) -> Self {
        Self {
            needle,
            case_sensitive,
            line_no: 1,
            pending_cr: false,
            buf: String::new(),
            giant_line: false,
            hits: Vec::new(),
            max_hits,
        }
    }

    fn push_text(&mut self, text: &str) -> Result<(), DecodeError> {
        for ch in text.chars() {
            if ch == '\0' {
                return Err(DecodeError::Binary);
            }
            if self.pending_cr {
                self.pending_cr = false;
                if ch == '\n' {
                    continue;
                }
            }
            match ch {
                '\r' => {
                    self.flush_line();
                    self.pending_cr = true;
                }
                '\n' => self.flush_line(),
                _ => {
                    if self.buf.len().saturating_add(ch.len_utf8()) > MAX_LINE_BYTES {
                        self.giant_line = true;
                        return Err(DecodeError::GiantLine);
                    }
                    self.buf.push(ch);
                }
            }
        }
        Ok(())
    }

    fn flush_line(&mut self) {
        if self.hits.len() < self.max_hits
            && let Some(hl) = find_literal_in_line(&self.buf, self.needle, self.case_sensitive)
        {
            let (snippet, rel) = bounded_snippet(&self.buf, hl);
            self.hits.push((self.line_no, snippet, rel));
        }
        self.buf.clear();
        self.line_no += 1;
    }

    fn finish(mut self) -> Vec<LineHit> {
        if !self.buf.is_empty() {
            self.flush_line();
        }
        self.hits
    }
}

/// Incrementally decodes and scans a plain-text stream (UTF-8 or BOM-marked
/// UTF-16 LE/BE) with chunk-boundary safety, split CRLF handling, post-decode
/// NUL checks, and shared byte-budget accounting.
pub(super) fn scan_plain_stream(
    reader: &mut impl Read,
    chunk_size: usize,
    needle: &str,
    case_sensitive: bool,
    remaining_hits: usize,
    shared_bytes: &AtomicU64,
    cancel: &AtomicBool,
) -> StreamScanResult {
    let chunk_len = chunk_size.clamp(1, STREAM_CHUNK_BYTES);
    let mut raw_buf = vec![0u8; chunk_len];
    let mut carry = Vec::<u8>::new();
    let mut encoding = Encoding::Unknown;
    let mut pending_surrogate: Option<u16> = None;
    let mut scanner = LineScanner::new(needle, case_sensitive, remaining_hits);
    let mut file_bytes = 0u64;
    let mut budget_hit = false;

    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(("Cancelled", file_bytes));
        }
        let read = match reader.read(&mut raw_buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(_) => return Err(("Read error", file_bytes)),
        };
        let next_total = shared_bytes.fetch_add(read as u64, Ordering::Relaxed) + read as u64;
        file_bytes = file_bytes.saturating_add(read as u64);
        if file_bytes > MAX_PLAIN_FILE_BYTES {
            return Err(("Too large", file_bytes));
        }
        if next_total > MAX_JOB_BYTES {
            budget_hit = true;
            break;
        }
        carry.extend_from_slice(&raw_buf[..read]);
        if encoding == Encoding::Unknown {
            if carry.len() < 2 {
                continue;
            }
            if carry.starts_with(&[0xFF, 0xFE]) {
                encoding = Encoding::Utf16Le;
                carry.drain(..2);
            } else if carry.starts_with(&[0xFE, 0xFF]) {
                encoding = Encoding::Utf16Be;
                carry.drain(..2);
            } else if carry.len() < 3 && [0xEF, 0xBB, 0xBF].starts_with(&carry) {
                continue;
            } else {
                encoding = Encoding::Utf8;
                if carry.starts_with(&[0xEF, 0xBB, 0xBF]) {
                    carry.drain(..3);
                }
            }
        }
        match decode_carry(encoding, &mut carry, &mut pending_surrogate, false) {
            Ok(decoded) => {
                if let Err(err) = scanner.push_text(&decoded) {
                    let label = match err {
                        DecodeError::Binary => "Binary file (NUL byte)",
                        DecodeError::GiantLine => "Line exceeded 256 KiB",
                    };
                    return Err((label, file_bytes));
                }
            }
            Err(_) => return Err(("Invalid text encoding", file_bytes)),
        }
    }
    if !budget_hit {
        if encoding == Encoding::Unknown && !carry.is_empty() {
            encoding = Encoding::Utf8;
        }
        if encoding != Encoding::Unknown {
            match decode_carry(encoding, &mut carry, &mut pending_surrogate, true) {
                Ok(decoded) => {
                    if let Err(err) = scanner.push_text(&decoded) {
                        let label = match err {
                            DecodeError::Binary => "Binary file (NUL byte)",
                            DecodeError::GiantLine => "Line exceeded 256 KiB",
                        };
                        return Err((label, file_bytes));
                    }
                }
                Err(_) => return Err(("Invalid text encoding", file_bytes)),
            }
        }
    }
    let _ = scanner.giant_line;
    Ok((scanner.finish(), file_bytes, budget_hit))
}

fn decode_carry(
    encoding: Encoding,
    carry: &mut Vec<u8>,
    pending_surrogate: &mut Option<u16>,
    eof: bool,
) -> Result<String, ()> {
    match encoding {
        Encoding::Utf8 => match std::str::from_utf8(carry) {
            Ok(valid) => {
                let s = valid.to_owned();
                carry.clear();
                Ok(s)
            }
            Err(err) if err.error_len().is_none() && !eof => {
                let valid_len = err.valid_up_to();
                let s = std::str::from_utf8(&carry[..valid_len])
                    .map_err(|_| ())?
                    .to_owned();
                carry.drain(..valid_len);
                Ok(s)
            }
            Err(_) => Err(()),
        },
        Encoding::Utf16Le | Encoding::Utf16Be => {
            let pair_count = carry.len() / 2;
            if eof && !carry.len().is_multiple_of(2) {
                return Err(());
            }
            let mut out = String::new();
            for i in 0..pair_count {
                let b = [carry[2 * i], carry[2 * i + 1]];
                let unit = if encoding == Encoding::Utf16Le {
                    u16::from_le_bytes(b)
                } else {
                    u16::from_be_bytes(b)
                };
                if let Some(high) = pending_surrogate.take() {
                    if !(0xDC00..=0xDFFF).contains(&unit) {
                        return Err(());
                    }
                    let cp =
                        0x10000 + (((u32::from(high) - 0xD800) << 10) | (u32::from(unit) - 0xDC00));
                    out.push(char::from_u32(cp).ok_or(())?);
                } else if (0xD800..=0xDBFF).contains(&unit) {
                    pending_surrogate.replace(unit);
                } else if (0xDC00..=0xDFFF).contains(&unit) {
                    return Err(());
                } else {
                    out.push(char::from_u32(u32::from(unit)).ok_or(())?);
                }
            }
            carry.drain(..pair_count * 2);
            if eof && pending_surrogate.is_some() {
                return Err(());
            }
            Ok(out)
        }
        Encoding::Unknown => Ok(String::new()),
    }
}

/// Scans extracted text (from the isolated document worker) line by line.
pub(super) fn scan_extracted_document(
    item: &ManifestItem,
    ext: &DocumentExtraction,
    needle: &str,
    case_sensitive: bool,
    remaining_hits: usize,
) -> (Vec<ContentHit>, Option<&'static str>) {
    match ext.status {
        ExtractionStatus::Ok => {
            let mut scanner = LineScanner::new(needle, case_sensitive, remaining_hits);
            if let Err(err) = scanner.push_text(&ext.text) {
                let reason = match err {
                    DecodeError::Binary => "Binary document text",
                    DecodeError::GiantLine => "Line exceeded 256 KiB",
                };
                return (Vec::new(), Some(reason));
            }
            let found = scanner.finish();
            if found.is_empty() {
                let reason = if !ext.complete || ext.excerpt_truncated {
                    "No match in excerpt"
                } else {
                    "No match"
                };
                return (Vec::new(), Some(reason));
            }
            let hits = found
                .into_iter()
                .map(|(line, snippet, highlight)| ContentHit {
                    path: item.path.clone(),
                    stamp: item.stamp,
                    line,
                    snippet,
                    highlight,
                    part_label: (!ext.part_label.is_empty()).then(|| ext.part_label.clone()),
                    complete: ext.complete,
                    excerpt_truncated: ext.excerpt_truncated,
                })
                .collect();
            (hits, None)
        }
        ExtractionStatus::Encrypted => (Vec::new(), Some("Encrypted document")),
        ExtractionStatus::Malformed => (Vec::new(), Some("Malformed document")),
        ExtractionStatus::Unsupported => (Vec::new(), Some("Unsupported document")),
        ExtractionStatus::TooLarge => (Vec::new(), Some("Too large")),
        ExtractionStatus::Empty => (Vec::new(), Some("No extractable text")),
        ExtractionStatus::TimedOut => (Vec::new(), Some("Timed out or cancelled")),
        ExtractionStatus::IsolationUnavailable => {
            (Vec::new(), Some("Worker isolation unavailable"))
        }
    }
}

/// Executes an explicitly authorized scan over `manifest.eligible` with up to
/// 2 concurrent plain readers sharing one byte budget, and sequential isolated
/// extraction for documents.
pub(super) fn run_scan(
    host: Arc<dyn FileActions>,
    manifest: &[ManifestItem],
    needle: &str,
    case_sensitive: bool,
    cancel: &AtomicBool,
    progress: &AtomicUsize,
) -> ScanReport {
    let shared_bytes = Arc::new(AtomicU64::new(0));
    let total_hits = Arc::new(AtomicUsize::new(0));
    let mut plain = Vec::new();
    let mut docs = Vec::new();
    for item in manifest {
        match item.kind {
            CandidateKind::PlainText => plain.push(item.clone()),
            CandidateKind::Document => docs.push(item.clone()),
            CandidateKind::Unsupported => {}
        }
    }

    let mut report = ScanReport::default();
    // Run up to 2 concurrent plain-text readers sharing the single job budget.
    if !plain.is_empty() {
        let queue = Arc::new(Mutex::new(plain.into_iter()));
        let mut worker_reports = Vec::new();
        std::thread::scope(|scope| {
            let mut joined = Vec::new();
            for _ in 0..MAX_PLAIN_READERS {
                let host = host.clone();
                let queue = queue.clone();
                let shared_bytes = shared_bytes.clone();
                let total_hits = total_hits.clone();
                let needle = needle.to_owned();
                joined.push(scope.spawn(move || {
                    let mut local = ScanReport::default();
                    loop {
                        if cancel.load(Ordering::Relaxed) {
                            local.cancelled = true;
                            break;
                        }
                        if total_hits.load(Ordering::Relaxed) >= MAX_HITS {
                            local.hit_limit_reached = true;
                            break;
                        }
                        if shared_bytes.load(Ordering::Relaxed) >= MAX_JOB_BYTES {
                            local.budget_reached = true;
                            break;
                        }
                        let Some(item) = queue.lock().unwrap().next() else {
                            break;
                        };
                        progress.fetch_add(1, Ordering::Relaxed);
                        let (mut file, before) =
                            match host.open_verified_read(&item.path, Some(item.stamp)) {
                                Ok(pair) => pair,
                                Err(msg) if msg.contains("changed") => {
                                    local.bump("Changed before reading");
                                    continue;
                                }
                                Err(_) => {
                                    local.bump("Access denied or unsafe path");
                                    continue;
                                }
                            };
                        if before.modified != item.stamp.modified || before.directory {
                            local.bump("Changed before reading");
                            continue;
                        }
                        let remain = MAX_HITS.saturating_sub(total_hits.load(Ordering::Relaxed));
                        match scan_plain_stream(
                            &mut file,
                            STREAM_CHUNK_BYTES,
                            &needle,
                            case_sensitive,
                            remain,
                            &shared_bytes,
                            cancel,
                        ) {
                            Ok((found, bytes, budget_hit)) => {
                                local.bytes_read = local.bytes_read.saturating_add(bytes);
                                // Recheck identity/modification on the open handle; discard provisional hits on change.
                                let still_same = host.stamp_open(&file).is_ok_and(|after| {
                                    after.volume == before.volume
                                        && after.id == before.id
                                        && after.created == before.created
                                        && after.modified == before.modified
                                });
                                if !still_same {
                                    local.bump("Changed while reading");
                                    continue;
                                }
                                local.scanned_files += 1;
                                if budget_hit {
                                    local.budget_reached = true;
                                    local.bump("Partial (job budget)");
                                } else if found.is_empty() {
                                    local.bump("No match");
                                }
                                for (line, snippet, highlight) in found {
                                    if total_hits.fetch_add(1, Ordering::Relaxed) >= MAX_HITS {
                                        local.hit_limit_reached = true;
                                        break;
                                    }
                                    local.hits.push(ContentHit {
                                        path: item.path.clone(),
                                        stamp: before,
                                        line,
                                        snippet,
                                        highlight,
                                        part_label: None,
                                        complete: !budget_hit,
                                        excerpt_truncated: budget_hit,
                                    });
                                }
                            }
                            Err((reason, bytes)) => {
                                local.bytes_read = local.bytes_read.saturating_add(bytes);
                                if reason == "Cancelled" {
                                    local.cancelled = true;
                                    break;
                                }
                                local.bump(reason);
                            }
                        }
                    }
                    local
                }));
            }
            for h in joined {
                if let Ok(r) = h.join() {
                    worker_reports.push(r);
                }
            }
        });
        for r in worker_reports {
            report.merge(r);
        }
    }

    // Documents run sequentially through the isolated extraction worker.
    for item in docs {
        if cancel.load(Ordering::Relaxed) {
            report.cancelled = true;
            break;
        }
        if total_hits.load(Ordering::Relaxed) >= MAX_HITS {
            report.hit_limit_reached = true;
            break;
        }
        if shared_bytes.load(Ordering::Relaxed) >= MAX_JOB_BYTES {
            report.budget_reached = true;
            break;
        }
        progress.fetch_add(1, Ordering::Relaxed);
        match host.extract_document(&item.path, Some(item.stamp), cancel) {
            Ok(ext) => {
                if ext.status == ExtractionStatus::Ok {
                    shared_bytes.fetch_add(item.stamp.size, Ordering::Relaxed);
                    report.scanned_files += 1;
                    report.bytes_read = report.bytes_read.saturating_add(item.stamp.size);
                }
                let remain = MAX_HITS.saturating_sub(total_hits.load(Ordering::Relaxed));
                let (hits, reason) =
                    scan_extracted_document(&item, &ext, needle, case_sensitive, remain);
                if let Some(r) = reason {
                    report.bump(r);
                }
                for hit in hits {
                    if total_hits.fetch_add(1, Ordering::Relaxed) >= MAX_HITS {
                        report.hit_limit_reached = true;
                        break;
                    }
                    report.hits.push(hit);
                }
            }
            Err(_) => {
                report.bump("Extraction failed");
            }
        }
    }
    report.unscanned_files = manifest.len().saturating_sub(report.scanned_files);
    report
}

enum Stage {
    Reviewing,
    Ready(ScanManifest),
    Scanning {
        manifest: ScanManifest,
        cancel: Arc<AtomicBool>,
        progress: Arc<AtomicUsize>,
        rx: Receiver<ScanReport>,
    },
    Done {
        manifest: ScanManifest,
        report: ScanReport,
    },
}

#[derive(Default)]
pub(super) struct ContentState {
    open: bool,
    needle: String,
    case_sensitive: bool,
    raw_paths: Vec<String>,
    stage: Option<Stage>,
    review_job: Option<(Arc<AtomicBool>, Receiver<ScanManifest>)>,
    viewer_hit: Option<ContentHit>,
    viewer_note: Option<String>,
    issue: Option<String>,
}

impl ContentState {
    pub(super) fn is_open(&self) -> bool {
        self.open
    }

    pub(super) fn clear_and_close(&mut self) {
        if let Some((cancel, _)) = self.review_job.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(Stage::Scanning { cancel, .. }) = self.stage.take() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.needle.clear();
        self.raw_paths.clear();
        self.viewer_hit = None;
        self.viewer_note = None;
        self.issue = None;
        self.open = false;
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn collect_local_content_manifest(
    host: &dyn FileActions,
    client_factory: Option<ClientFactory>,
    original_query: &str,
    tag_names: &[String],
    metadata_query: &str,
    sort: Option<(ffinder_query_engine::SortField, SortDirection)>,
    preferred: Vec<String>,
    root_statuses: Vec<FolderRootStatus>,
    cancel: &AtomicBool,
    today: chrono::NaiveDate,
) -> Result<ScanManifest, String> {
    let mut warnings = Vec::new();
    let verified_tags = if !tag_names.is_empty() {
        let catalog = host.tags(None)?;
        let (verified, missing_tags, missing_items) =
            tags::evaluate_tags(host, &catalog, tag_names);
        if !missing_tags.is_empty() {
            warnings.push(format!("Unknown tag(s): {}.", missing_tags.join(", ")));
            return Ok(ScanManifest {
                warnings,
                ..Default::default()
            });
        }
        if missing_items > 0 {
            warnings.push(format!(
                "{missing_items} tagged item(s) could not be verified and were excluded."
            ));
        }
        Some(verified)
    } else {
        None
    };
    let paths: Vec<String> = if metadata_query.trim().is_empty() {
        verified_tags
            .unwrap_or_default()
            .into_iter()
            .map(|(p, _)| p)
            .collect()
    } else {
        let Some(factory) = client_factory else {
            return Err("Search service is unavailable for metadata filtering.".into());
        };
        let freeze = candidates::freeze_request(
            original_query,
            metadata_query,
            sort,
            preferred,
            None,
            root_statuses,
            0,
            today,
        )
        .map_err(|e| e.user_message())?;
        let mut client = factory();
        let report = candidates::collect_candidates(&mut *client, &freeze, cancel, |_| {})
            .map_err(|e| e.user_message())?;
        if report.needs_correction_consent {
            warnings.push(
                "Metadata query suggested a spelling correction; refine the query before scanning."
                    .into(),
            );
            return Ok(ScanManifest {
                warnings,
                ..Default::default()
            });
        }
        if report.partial {
            warnings
                .push("Candidate collection reached safety limit; scan list is partial.".into());
        }
        if report.uncertain_continuity {
            warnings.push("Service continuity could not be verified.".into());
        }
        warnings.extend(report.coverage_warnings);
        if let Some(verified) = verified_tags {
            let allowed: HashSet<String> = verified
                .into_iter()
                .map(|(p, _)| fold_name(&windows_path(&p)))
                .collect();
            report
                .rows
                .into_iter()
                .filter(|r| allowed.contains(&fold_name(&windows_path(r.path()))))
                .map(|r| r.path().to_owned())
                .collect()
        } else {
            report
                .rows
                .into_iter()
                .map(|r| r.path().to_owned())
                .collect()
        }
    };
    let mut manifest = build_manifest(host, &paths, cancel);
    manifest.warnings.extend(warnings);
    Ok(manifest)
}

impl FFinderGuiApp {
    /// Collects candidates for a combined `content:` + `tag:` / metadata query
    /// using metadata only (zero file contents read) and stops at Ready review.
    pub(super) fn open_content_search_for_local_query(
        &mut self,
        local: ffinder_query_engine::LocalQuery,
    ) {
        let Some(host) = self.file_actions.clone() else {
            self.state.last_action_issue =
                Some("Content search needs Windows file actions.".into());
            return;
        };
        let Some(content_clause) = local.content else {
            return;
        };
        self.content.clear_and_close();
        self.content.open = true;
        self.content.needle = content_clause.value;
        self.content.stage = Some(Stage::Reviewing);
        let original = self.state.search_text.clone();
        let tag_names: Vec<String> = local.tags.into_iter().map(|t| t.value).collect();
        let metadata_query = local.metadata_query;
        let sort = self.state.sort();
        let preferred = if !metadata_query.trim().is_empty() && sort.is_none() {
            self.state.recent.preferred()
        } else {
            Vec::new()
        };
        let roots = self.state.folder_roots.clone();
        let factory = self.client_factory.clone();
        let today = chrono::Local::now().date_naive();
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("content-local-manifest".into())
            .spawn(move || {
                let manifest = collect_local_content_manifest(
                    &*host,
                    Some(factory),
                    &original,
                    &tag_names,
                    &metadata_query,
                    sort,
                    preferred,
                    roots,
                    &flag,
                    today,
                )
                .unwrap_or_else(|err| ScanManifest {
                    warnings: vec![err],
                    ..Default::default()
                });
                let _ = tx.send(manifest);
            }) {
            Ok(_) => self.content.review_job = Some((cancel, rx)),
            Err(e) => {
                self.content.issue = Some(e.to_string());
                self.content.stage = None;
            }
        }
    }

    /// Opens the Content search modal for an explicit list of paths (metadata
    /// inspection only — NEVER reads file contents until the user clicks Start).
    pub(super) fn open_content_search(&mut self, paths: Vec<String>, initial_query: String) {
        let Some(host) = self.file_actions.clone() else {
            self.state.last_action_issue =
                Some("Content search needs Windows file actions.".into());
            return;
        };
        self.content.clear_and_close();
        self.content.open = true;
        self.content.needle = initial_query;
        self.content.raw_paths = paths.clone();
        self.content.stage = Some(Stage::Reviewing);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let (tx, rx) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("content-manifest".into())
            .spawn(move || {
                let manifest = build_manifest(&*host, &paths, &flag);
                let _ = tx.send(manifest);
            }) {
            Ok(_) => self.content.review_job = Some((cancel, rx)),
            Err(e) => {
                self.content.issue = Some(e.to_string());
                self.content.stage = None;
            }
        }
    }

    pub(super) fn drive_content(&mut self, ctx: &egui::Context) {
        if let Some((_, rx)) = &self.content.review_job {
            match rx.try_recv() {
                Ok(manifest) => {
                    self.content.review_job = None;
                    self.content.stage = Some(Stage::Ready(manifest));
                }
                Err(TryRecvError::Disconnected) => {
                    self.content.review_job = None;
                    self.content.issue = Some("Metadata check stopped.".into());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        let mut finished = None;
        let mut disconnected_manifest = None;
        if let Some(Stage::Scanning {
            manifest,
            cancel,
            rx,
            ..
        }) = &self.content.stage
        {
            match rx.try_recv() {
                Ok(mut report) => {
                    report.cancelled |= cancel.load(Ordering::Relaxed);
                    finished = Some((manifest.clone(), report));
                }
                Err(TryRecvError::Disconnected) => {
                    disconnected_manifest = Some(manifest.clone());
                }
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(40));
                }
            }
        }
        if let Some(manifest) = disconnected_manifest {
            self.content.stage = Some(Stage::Ready(manifest));
            self.content.issue = Some("Content scan stopped unexpectedly.".into());
        } else if let Some((manifest, report)) = finished {
            self.content.stage = Some(Stage::Done { manifest, report });
        }
        if !self.content.open {
            return;
        }
        let mut close = false;
        let mut start = false;
        let mut cancel_scan = false;
        let mut view_hit: Option<ContentHit> = None;
        let screen = ctx.screen_rect();
        let modal = egui::Modal::new(egui::Id::new("content_search_dialog")).show(ctx, |ui| {
            ui.set_width((screen.width() - 48.0).clamp(240.0, 680.0));
            ui.horizontal_wrapped(|ui| {
                accessible(ui.heading("Search file contents"), "Search file contents");
                close = ui.button("Close").clicked();
            });
            ui.weak("Nothing is read until you click Start. Queries and snippets are cleared when closed.");
            egui::ScrollArea::vertical()
                .id_salt("content_body")
                .max_height((screen.height() - 120.0).max(80.0))
                .min_scrolled_height((screen.height() - 120.0).max(80.0))
                .show(ui, |ui| {
                    if let Some(issue) = &self.content.issue {
                        ui.colored_label(ui.visuals().error_fg_color, issue);
                    }
                    let scanning = matches!(self.content.stage, Some(Stage::Scanning { .. }));
                    ui.add_enabled_ui(!scanning, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            accessible(
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.content.needle)
                                        .hint_text("Literal text to find")
                                        .desired_width(200.0),
                                ),
                                "Literal text to find",
                            );
                            ui.checkbox(&mut self.content.case_sensitive, "Match case");
                        });
                    });
                    ui.separator();
                    match &self.content.stage {
                        None => {
                            theme::muted(ui, "Choose files or folders first.");
                        }
                        Some(Stage::Reviewing) => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label("Checking file metadata (no file contents read yet)…");
                            });
                        }
                        Some(Stage::Ready(manifest)) => {
                            ui.label(format!(
                                "Ready to scan {} eligible file(s) (~{}). Plain text up to 32 MiB; documents up to 8 MiB in isolated worker (5 s, 128 MiB limit); 1 GiB job budget.",
                                manifest.eligible.len(),
                                size_text(manifest.approx_bytes)
                            ));
                            for (reason, count) in &manifest.skipped {
                                ui.weak(format!("Skipped ({reason}): {count}"));
                            }
                            for warning in &manifest.warnings {
                                ui.colored_label(ui.visuals().warn_fg_color, warning);
                            }
                            let can_start =
                                !manifest.eligible.is_empty() && !self.content.needle.is_empty();
                            if accessible(
                                ui.add_enabled(can_start, egui::Button::new("Start")),
                                "Start",
                            )
                            .clicked()
                            {
                                start = true;
                            }
                        }
                        Some(Stage::Scanning {
                            manifest, progress, ..
                        }) => {
                            let done = progress.load(Ordering::Relaxed);
                            ui.horizontal_wrapped(|ui| {
                                ui.spinner();
                                ui.label(format!(
                                    "Scanning {done} of {}…",
                                    manifest.eligible.len()
                                ));
                                if ui.button("Cancel").clicked() {
                                    cancel_scan = true;
                                }
                            });
                        }
                        Some(Stage::Done { manifest, report }) => {
                            ui.label(format!(
                                "{} hit(s) · {} scanned · {} unscanned · {}",
                                report.hits.len(),
                                report.scanned_files,
                                report.unscanned_files,
                                size_text(report.bytes_read)
                            ));
                            if report.cancelled {
                                ui.colored_label(ui.visuals().warn_fg_color, "Scan cancelled.");
                            }
                            if report.hit_limit_reached {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    "Reached the 1,000-hit limit.",
                                );
                            }
                            if report.budget_reached {
                                ui.colored_label(
                                    ui.visuals().warn_fg_color,
                                    "Reached the 1 GiB job budget.",
                                );
                            }
                            for (reason, count) in &report.reasons {
                                ui.weak(format!("{reason}: {count}"));
                            }
                            if !manifest.eligible.is_empty()
                                && !self.content.needle.is_empty()
                                && ui.button("Scan again").clicked()
                            {
                                start = true;
                            }
                            for hit in &report.hits {
                                ui.separator();
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(theme::strong(display_name_from_path(&hit.path)));
                                    ui.weak(format!("line {}", hit.line));
                                    if let Some(part) = &hit.part_label {
                                        ui.weak(part);
                                    }
                                    if !hit.complete || hit.excerpt_truncated {
                                        ui.colored_label(
                                            ui.visuals().warn_fg_color,
                                            "Partial excerpt",
                                        );
                                    }
                                    if ui.button("View").clicked() {
                                        view_hit = Some(hit.clone());
                                    }
                                });
                                ui.add(egui::Label::new(&hit.snippet).wrap());
                            }
                        }
                    }
                    if let Some(hit) = &self.content.viewer_hit {
                        ui.separator();
                        ui.label(theme::strong(format!("Viewing {} (line {})", hit.path, hit.line)));
                        if let Some(note) = &self.content.viewer_note {
                            ui.colored_label(ui.visuals().warn_fg_color, note);
                        }
                        ui.monospace(&hit.snippet);
                    }
                });
        });
        if close || modal.should_close() {
            self.content.clear_and_close();
            return;
        }
        if cancel_scan && let Some(Stage::Scanning { cancel, .. }) = &self.content.stage {
            cancel.store(true, Ordering::Relaxed);
        }
        if let Some(hit) = view_hit {
            let note = self
                .file_actions
                .as_ref()
                .and_then(|host| match host.inspect(&hit.path) {
                    Ok(now)
                        if now.volume == hit.stamp.volume
                            && now.id == hit.stamp.id
                            && now.modified == hit.stamp.modified =>
                    {
                        None
                    }
                    _ => Some("File changed or became unavailable since the scan ran.".into()),
                });
            self.content.viewer_note = note;
            self.content.viewer_hit = Some(hit);
        }
        if start {
            let manifest = match &self.content.stage {
                Some(Stage::Ready(m)) | Some(Stage::Done { manifest: m, .. }) => m.clone(),
                _ => return,
            };
            let Some(host) = self.file_actions.clone() else {
                return;
            };
            self.content.viewer_hit = None;
            self.content.viewer_note = None;
            let needle = self.content.needle.clone();
            let case_sensitive = self.content.case_sensitive;
            let cancel = Arc::new(AtomicBool::new(false));
            let progress = Arc::new(AtomicUsize::new(0));
            let flag = cancel.clone();
            let prog = progress.clone();
            let items = manifest.eligible.clone();
            let (tx, rx) = mpsc::sync_channel(1);
            match std::thread::Builder::new()
                .name("content-scan".into())
                .spawn(move || {
                    let report = run_scan(host, &items, &needle, case_sensitive, &flag, &prog);
                    let _ = tx.send(report);
                }) {
                Ok(_) => {
                    self.content.stage = Some(Stage::Scanning {
                        manifest,
                        cancel,
                        progress,
                        rx,
                    });
                }
                Err(e) => self.content.issue = Some(e.to_string()),
            }
        }
        let _ = icon::SEARCH;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    struct CountingHost {
        inspects: Arc<AtomicUsize>,
        extracts: Arc<AtomicUsize>,
        stamps: Mutex<std::collections::HashMap<String, Result<FileStamp, String>>>,
        doc_reply: Mutex<Option<DocumentExtraction>>,
    }

    impl FileActions for CountingHost {
        fn copy(&self, _: &[String]) -> Result<(), String> {
            Ok(())
        }
        fn drag(&self, _: &[String]) -> Result<(), String> {
            Ok(())
        }
        fn seen(&self, _: &str) -> Result<crate::Seen, String> {
            Ok(None)
        }
        fn recycle(&self, _: &[(String, crate::Seen)]) -> Result<(), String> {
            Ok(())
        }
        fn picture(&self, _: &str, _: u32) -> Result<crate::Picture, String> {
            Err("none".into())
        }
        fn identity(&self, _: &std::fs::File) -> Option<(u64, [u8; 16])> {
            None
        }
        fn inspect(&self, path: &str) -> Result<FileStamp, String> {
            self.inspects.fetch_add(1, Ordering::Relaxed);
            self.stamps
                .lock()
                .unwrap()
                .get(path)
                .cloned()
                .unwrap_or_else(|| Err("missing".into()))
        }
        fn extract_document(
            &self,
            _: &str,
            _: Option<FileStamp>,
            cancel: &AtomicBool,
        ) -> Result<DocumentExtraction, String> {
            if cancel.load(Ordering::Relaxed) {
                return Err("cancelled".into());
            }
            self.extracts.fetch_add(1, Ordering::Relaxed);
            self.doc_reply
                .lock()
                .unwrap()
                .clone()
                .ok_or_else(|| "none".into())
        }
        fn open_verified_read(
            &self,
            path: &str,
            expected: Option<FileStamp>,
        ) -> Result<(std::fs::File, FileStamp), String> {
            let stamp = self.inspect(path)?;
            if let Some(exp) = expected
                && (exp.volume != stamp.volume
                    || exp.id != stamp.id
                    || exp.created != stamp.created)
            {
                return Err("The file changed before reading began.".into());
            }
            let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
            Ok((file, stamp))
        }
        fn stamp_open(&self, file: &std::fs::File) -> Result<FileStamp, String> {
            let len = file.metadata().map_err(|e| e.to_string())?.len();
            // Return matching stamp from map by size when test files stay unchanged.
            let guard = self.stamps.lock().unwrap();
            guard
                .values()
                .filter_map(|r| r.as_ref().ok())
                .find(|s| s.size == len)
                .copied()
                .ok_or_else(|| "changed".into())
        }
    }

    fn stamp(id: u8, size: u64) -> FileStamp {
        FileStamp {
            volume: 1,
            id: [id; 16],
            created: 10,
            modified: 20,
            size,
            directory: false,
        }
    }

    #[test]
    fn scan_requires_explicit_start_and_honors_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.txt");
        let b = dir.path().join("b.txt");
        std::fs::write(&a, "alpha needle\n").unwrap();
        std::fs::write(&b, "beta needle\n").unwrap();
        let a_str = windows_path(&a.to_string_lossy());
        let b_str = windows_path(&b.to_string_lossy());
        let host = Arc::new(CountingHost {
            inspects: Arc::new(AtomicUsize::new(0)),
            extracts: Arc::new(AtomicUsize::new(0)),
            stamps: Mutex::new(std::collections::HashMap::from([
                (a_str.clone(), Ok(stamp(1, 13))),
                (b_str.clone(), Ok(stamp(2, 12))),
            ])),
            doc_reply: Mutex::new(None),
        });
        let manifest = build_manifest(
            &*host,
            &[a_str.clone(), b_str.clone()],
            &AtomicBool::new(false),
        );
        // Metadata inspection happened; zero content extraction happened.
        assert_eq!(host.inspects.load(Ordering::Relaxed), 2);
        assert_eq!(host.extracts.load(Ordering::Relaxed), 0);
        assert_eq!(manifest.eligible.len(), 2);

        // Pre-cancelled run reads zero files and returns zero hits.
        let cancelled = run_scan(
            host.clone(),
            &manifest.eligible,
            "needle",
            false,
            &AtomicBool::new(true),
            &AtomicUsize::new(0),
        );
        assert!(cancelled.cancelled);
        assert!(cancelled.hits.is_empty());
        assert_eq!(cancelled.scanned_files, 0);

        // Explicit start scans both eligible files and returns exact hits.
        let done = run_scan(
            host,
            &manifest.eligible,
            "needle",
            false,
            &AtomicBool::new(false),
            &AtomicUsize::new(0),
        );
        assert_eq!(done.scanned_files, 2);
        assert_eq!(done.hits.len(), 2);
    }

    #[test]
    fn streaming_matcher_handles_boundaries_unicode_utf16_and_errors() {
        let cancel = AtomicBool::new(false);
        // Match across every small chunk boundary size 1..=16, split CRLF, missing final newline.
        let sample = "first\r\nhello İ мир\r\nlast needle".as_bytes();
        for chunk in 1..=16 {
            let budget = AtomicU64::new(0);
            let (hits, bytes, cut) = scan_plain_stream(
                &mut Cursor::new(sample),
                chunk,
                "i\u{307} мир",
                false,
                10,
                &budget,
                &cancel,
            )
            .unwrap();
            assert!(!cut);
            assert_eq!(bytes, sample.len() as u64);
            assert_eq!(hits.len(), 1, "chunk={chunk}");
            assert_eq!(hits[0].0, 2);
            assert_eq!(&hits[0].1[hits[0].2.0..hits[0].2.1], "İ мир");
        }
        // UTF-16 LE BOM matches cleanly; UTF-16 with NUL is rejected as binary.
        let mut utf16 = vec![0xFF, 0xFE];
        for unit in "line1\r\nFindMe".encode_utf16() {
            utf16.extend_from_slice(&unit.to_le_bytes());
        }
        let (hits, _, _) = scan_plain_stream(
            &mut Cursor::new(&utf16),
            3,
            "findme",
            false,
            10,
            &AtomicU64::new(0),
            &cancel,
        )
        .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, 2);

        let mut utf16_nul = vec![0xFF, 0xFE];
        for unit in "ab\0cd".encode_utf16() {
            utf16_nul.extend_from_slice(&unit.to_le_bytes());
        }
        let err = scan_plain_stream(
            &mut Cursor::new(&utf16_nul),
            2,
            "ab",
            false,
            10,
            &AtomicU64::new(0),
            &cancel,
        )
        .unwrap_err();
        assert_eq!(err.0, "Binary file (NUL byte)");

        // UTF-8 BOM split across 1-byte and 2-byte reads is stripped cleanly.
        let mut bom_utf8 = vec![0xEF, 0xBB, 0xBF];
        bom_utf8.extend_from_slice(b"needle");
        for chunk in [1usize, 2, 3, 8] {
            let (hits, _, _) = scan_plain_stream(
                &mut Cursor::new(&bom_utf8),
                chunk,
                "needle",
                true,
                10,
                &AtomicU64::new(0),
                &cancel,
            )
            .unwrap();
            assert_eq!(hits.len(), 1, "chunk={chunk}");
            assert_eq!(hits[0].1, "needle");
            assert_eq!(hits[0].2, (0, 6));
        }

        // Invalid UTF-8 AFTER a provisional hit discards provisional hits completely.
        let mut bad_after_hit = b"match here\n".to_vec();
        bad_after_hit.extend_from_slice(&[0xFF, 0xFE, 0xFD]);
        assert!(
            scan_plain_stream(
                &mut Cursor::new(&bad_after_hit),
                4,
                "match",
                false,
                10,
                &AtomicU64::new(0),
                &cancel,
            )
            .is_err()
        );

        // Giant line exceeding 256 KiB is rejected cleanly.
        let giant = "x".repeat(MAX_LINE_BYTES + 10);
        assert_eq!(
            scan_plain_stream(
                &mut Cursor::new(giant.as_bytes()),
                1024,
                "x",
                false,
                10,
                &AtomicU64::new(0),
                &cancel,
            )
            .unwrap_err()
            .0,
            "Line exceeded 256 KiB"
        );
    }

    #[test]
    fn document_partial_excerpt_reports_no_match_in_excerpt() {
        let item = ManifestItem {
            path: r"C:\docs\slides.pptx".into(),
            stamp: stamp(9, 100),
            kind: CandidateKind::Document,
        };
        let ext = DocumentExtraction {
            status: ExtractionStatus::Ok,
            part_label: "First slide".into(),
            complete: false,
            excerpt_truncated: true,
            text: "Slide one content".into(),
            detail: String::new(),
        };
        let (hits, reason) = scan_extracted_document(&item, &ext, "slide two", false, 10);
        assert!(hits.is_empty());
        assert_eq!(reason, Some("No match in excerpt"));

        // Synthetic heading "First slide" was stripped by worker, so literal search must NOT match it.
        let (heading_hits, heading_reason) =
            scan_extracted_document(&item, &ext, "first slide", false, 10);
        assert!(heading_hits.is_empty());
        assert_eq!(heading_reason, Some("No match in excerpt"));

        // Real match inside excerpt preserves part_label and partial flag.
        let (ok_hits, ok_reason) = scan_extracted_document(&item, &ext, "slide one", false, 10);
        assert!(ok_reason.is_none());
        assert_eq!(ok_hits.len(), 1);
        assert_eq!(ok_hits[0].part_label.as_deref(), Some("First slide"));
        assert!(!ok_hits[0].complete);
    }

    #[test]
    fn content_dialog_fits_a_narrow_window() {
        for scale in [1.0, 1.5, 2.0] {
            let mut app = FFinderGuiApp::with_state(
                StartupErrorClient {
                    error: GuiServiceError::transport("offline"),
                },
                FFinderGuiState::new(),
            );
            app.last_refresh_attempt = Some(std::time::Instant::now());
            app.file_actions = Some(Arc::new(CountingHost {
                inspects: Arc::new(AtomicUsize::new(0)),
                extracts: Arc::new(AtomicUsize::new(0)),
                stamps: Mutex::new(std::collections::HashMap::new()),
                doc_reply: Mutex::new(None),
            }));
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(480.0, 360.0),
                )),
                ..Default::default()
            };
            input
                .viewports
                .get_mut(&egui::ViewportId::ROOT)
                .unwrap()
                .native_pixels_per_point = Some(scale);
            app.open_content_search(vec![], "hello".into());
            let mut nodes = std::collections::BTreeMap::new();
            for _ in 0..4 {
                if let Some(update) = ctx
                    .run(input.clone(), |ctx| app.render_frame(ctx))
                    .platform_output
                    .accesskit_update
                {
                    for (id, node) in update.nodes {
                        nodes.insert(id, node);
                    }
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            for label in ["Search file contents", "Close", "Literal text to find"] {
                let bounds = nodes
                    .values()
                    .find(|n| {
                        (n.label() == Some(label) || n.value() == Some(label))
                            && n.bounds().is_some()
                    })
                    .unwrap_or_else(|| panic!("missing {label} at scale {scale}"))
                    .bounds()
                    .unwrap();
                assert!(
                    bounds.x0 >= 0.0
                        && bounds.x1 <= 480.0
                        && bounds.y0 >= 0.0
                        && bounds.y1 <= 360.0,
                    "{label}: {bounds:?} at scale {scale}"
                );
            }
        }
    }

    #[test]
    fn combined_tag_metadata_and_content_after_pagination() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("f1200.txt");
        std::fs::write(&target, "contains red fox\n").unwrap();
        let target_str = windows_path(&target.to_string_lossy());
        let target_stamp = stamp(12, 17);
        struct TagAndReadHost {
            catalog: Mutex<ffinder_user_profile::tags::TagCatalog>,
            target: String,
            target_stamp: FileStamp,
            reads: Arc<AtomicUsize>,
        }
        impl FileActions for TagAndReadHost {
            fn copy(&self, _: &[String]) -> Result<(), String> {
                Ok(())
            }
            fn drag(&self, _: &[String]) -> Result<(), String> {
                Ok(())
            }
            fn seen(&self, _: &str) -> Result<crate::Seen, String> {
                Ok(None)
            }
            fn recycle(&self, _: &[(String, crate::Seen)]) -> Result<(), String> {
                Ok(())
            }
            fn picture(&self, _: &str, _: u32) -> Result<crate::Picture, String> {
                Err("none".into())
            }
            fn identity(&self, _: &std::fs::File) -> Option<(u64, [u8; 16])> {
                None
            }
            fn inspect(&self, path: &str) -> Result<FileStamp, String> {
                if fold_name(&windows_path(path)) == fold_name(&self.target) {
                    Ok(self.target_stamp)
                } else {
                    Err("missing".into())
                }
            }
            fn tags(
                &self,
                _: Option<ffinder_user_profile::tags::TagEdit>,
            ) -> Result<ffinder_user_profile::tags::TagCatalog, String> {
                Ok(self.catalog.lock().unwrap().clone())
            }
            fn open_verified_read(
                &self,
                path: &str,
                _: Option<FileStamp>,
            ) -> Result<(std::fs::File, FileStamp), String> {
                self.reads.fetch_add(1, Ordering::Relaxed);
                let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
                Ok((f, self.target_stamp))
            }
            fn stamp_open(&self, _: &std::fs::File) -> Result<FileStamp, String> {
                Ok(self.target_stamp)
            }
        }
        let cat = ffinder_user_profile::tags::TagCatalog::default();
        let edit = cat.edit(ffinder_user_profile::tags::TagAction::CreateTag {
            name: "work".into(),
            color: None,
        });
        let cat = cat.apply(edit, 1).unwrap();
        let tid = cat.tags[0].id;
        let assign = cat.edit(ffinder_user_profile::tags::TagAction::Assign {
            path: target_str.clone(),
            stamp: target_stamp,
            tag_id: tid,
        });
        let cat = cat.apply(assign, 1).unwrap();
        let reads = Arc::new(AtomicUsize::new(0));
        let host = Arc::new(TagAndReadHost {
            catalog: Mutex::new(cat),
            target: target_str.clone(),
            target_stamp,
            reads: reads.clone(),
        });
        #[derive(Clone)]
        struct Paged {
            last: String,
        }
        impl GuiIpcClient for Paged {
            fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, GuiServiceError> {
                let IpcRequest::Search(search) = request else {
                    return Err(GuiServiceError::transport("unexpected"));
                };
                assert!(!search.query.contains("tag:") && !search.query.contains("content:"));
                let (count, next) = match search.page.offset {
                    0 => (600, Some(600)),
                    600 => (601, None),
                    _ => panic!(),
                };
                let rows = (search.page.offset..search.page.offset + count)
                    .map(|i| {
                        let p = if i == 1200 {
                            self.last.clone()
                        } else {
                            format!("C:/d/f{i:04}.txt")
                        };
                        ffinder_query_engine::SearchResultRow::new(
                            ffinder_core_model::ItemId::new(i as u64 + 1),
                            p,
                        )
                    })
                    .collect();
                Ok(IpcResponse::Search {
                    generation: SnapshotGeneration::new(4),
                    rows,
                    next_offset: next,
                    corrected: None,
                })
            }
        }
        let last = target_str.clone();
        let factory: ClientFactory = Arc::new(move || Box::new(Paged { last: last.clone() }));
        let manifest = collect_local_content_manifest(
            &*host,
            Some(factory),
            r#"content:"red fox" tag:work ext:txt"#,
            &["work".into()],
            "ext:txt",
            None,
            Vec::new(),
            Vec::new(),
            &AtomicBool::new(false),
            chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap(),
        )
        .unwrap();
        // Zero content reads before explicit Start.
        assert_eq!(reads.load(Ordering::Relaxed), 0);
        assert_eq!(manifest.eligible.len(), 1);
        assert_eq!(manifest.eligible[0].path, target_str);
        // Explicit Start runs the scan and matches the single tagged item.
        let report = run_scan(
            host,
            &manifest.eligible,
            "red fox",
            false,
            &AtomicBool::new(false),
            &AtomicUsize::new(0),
        );
        assert_eq!(reads.load(Ordering::Relaxed), 1);
        assert_eq!(report.hits.len(), 1);
        assert_eq!(report.hits[0].path, target_str);
    }
}
