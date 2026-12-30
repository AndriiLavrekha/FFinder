//! Restricted out-of-process document extraction worker (ADR 0015).
//!
//! Unsafe boundary: launches `ffinder.exe extract-worker` under a restricted
//! token (`DISABLE_MAX_PRIVILEGE`), a Job Object (`KILL_ON_JOB_CLOSE`, 1 active
//! process, 128 MiB memory, `UILIMIT_ALL`), `PROC_THREAD_ATTRIBUTE_HANDLE_LIST`
//! containing only `[stdin, stdout, NUL stderr]`, a minimal environment, and a
//! read-only system working directory. Zero paths, queries, or document bytes
//! ever appear on command lines. Fails closed if isolation cannot be created.

use ffinder_gui::{
    ArchiveIntegrityReport, ArchiveListing, ArchiveMember, DocumentExtraction, ExtractionStatus,
    IntegrityStatus,
};
use quick_xml::{Reader, events::Event};
use std::io::{self, Cursor, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{
    GENERIC_WRITE, HANDLE, HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, LocalFree,
    SetHandleInformation, WAIT_OBJECT_0,
};
use windows_sys::Win32::Security::Authorization::ConvertStringSidToSidW;
use windows_sys::Win32::Security::{
    CreateRestrictedToken, DISABLE_MAX_PRIVILEGE, GetLengthSid, PSID, SECURITY_ATTRIBUTES,
    SID_AND_ATTRIBUTES, SetTokenInformation, TOKEN_ADJUST_DEFAULT, TOKEN_ASSIGN_PRIMARY,
    TOKEN_DUPLICATE, TOKEN_MANDATORY_LABEL, TOKEN_QUERY, TokenIntegrityLevel,
};
const SE_GROUP_INTEGRITY: u32 = 0x0000_0020;
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_TYPE_PIPE,
    GetFileType, OPEN_EXISTING,
};
use windows_sys::Win32::System::Console::{GetStdHandle, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_PROCESS_MEMORY,
    JOB_OBJECT_UILIMIT_DESKTOP, JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_UI_RESTRICTIONS, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JobObjectBasicUIRestrictions, JobObjectExtendedLimitInformation, SetInformationJobObject,
    TerminateJobObject,
};
use windows_sys::Win32::System::Pipes::CreatePipe;
use windows_sys::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessAsUserW,
    DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess,
    InitializeProcThreadAttributeList, OpenProcessToken, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess,
    UpdateProcThreadAttribute, WaitForSingleObject,
};
use zip::ZipArchive;

pub const WORKER_ARG: &str = "extract-worker";
pub const OPCODE_DOCUMENT: u8 = 1;
pub const OPCODE_LNK: u8 = 2;
pub const OPCODE_IMAGE_FINGERPRINT: u8 = 3;
pub const OPCODE_ZIP_INSPECT: u8 = 4;
pub const OPCODE_ZIP_VERIFY: u8 = 5;
pub const OPCODE_ZIP_EXTRACT_MEMBER: u8 = 6;
pub const OPCODE_IMAGE_CONVERT: u8 = 7;
pub const OPCODE_IMAGES_TO_PDF: u8 = 8;
pub const OPCODE_PDF_VERIFY: u8 = 9;
pub const MAX_PDF_INPUT_IMAGES: usize = 64;
pub const MAX_PDF_BATCH_BYTES: usize = 24 * 1024 * 1024;
pub const FRAME_READ_REQ: u8 = 1;
pub const FRAME_RESULT: u8 = 2;
pub const FRAME_PROGRESS: u8 = 3;
pub const FRAME_DATA_CHUNK: u8 = 4;
pub const ZIP_CD_DEADLINE: Duration = Duration::from_secs(10);
pub const ZIP_MEMBER_DEADLINE: Duration = Duration::from_secs(30);
pub const ZIP_JOB_DEADLINE: Duration = Duration::from_secs(120);
pub const ZIP_STALL_TIMEOUT: Duration = Duration::from_secs(5);
pub const MAX_LNK_BYTES: usize = 1024 * 1024;
pub const MAX_IMAGE_INPUT_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_IMAGE_DIM: u32 = 16_384;
pub const MAX_IMAGE_ALLOC_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_THUMB_SIDE: u32 = 256;
pub const MAX_DOC_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_EXPANDED_BYTES: usize = 1024 * 1024;
pub const MAX_EXCERPT_BYTES: usize = 64 * 1024;
pub const MAX_ENTRIES: usize = 4096;
pub const MAX_FRAME_REQUEST_BYTES: usize = MAX_IMAGE_INPUT_BYTES + 1024;
pub const MAX_FRAME_RESPONSE_BYTES: usize = 8 * 1024 * 1024;
pub const WORKER_MEMORY_LIMIT_BYTES: usize = 128 * 1024 * 1024;
pub const WORKER_DEADLINE: Duration = Duration::from_secs(5);
const POLL_INTERVAL: Duration = Duration::from_millis(25);
const JOB_OBJECT_UILIMIT_ALL: u32 = JOB_OBJECT_UILIMIT_DESKTOP
    | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
    | JOB_OBJECT_UILIMIT_EXITWINDOWS
    | JOB_OBJECT_UILIMIT_GLOBALATOMS
    | JOB_OBJECT_UILIMIT_HANDLES
    | JOB_OBJECT_UILIMIT_READCLIPBOARD
    | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
    | JOB_OBJECT_UILIMIT_WRITECLIPBOARD;
const OLE2_MAGIC: &[u8] = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1";

pub(crate) fn wide_null(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Validates and reads a bounded length-prefixed frame `[u32 le len][payload]`
/// before allocating memory for `payload`.
pub fn read_bounded_frame(reader: &mut impl Read, max_len: usize) -> io::Result<Vec<u8>> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > max_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Frame size outside allowed bounds.",
        ));
    }
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    Ok(buf)
}

/// Writes a bounded length-prefixed frame.
pub fn write_bounded_frame(
    writer: &mut impl Write,
    payload: &[u8],
    max_len: usize,
) -> io::Result<()> {
    if payload.is_empty() || payload.len() > max_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Frame size outside allowed bounds.",
        ));
    }
    let len = u32::try_from(payload.len())
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Frame too large."))?;
    writer.write_all(&len.to_le_bytes())?;
    writer.write_all(payload)?;
    writer.flush()
}

fn status_to_byte(status: ExtractionStatus) -> u8 {
    match status {
        ExtractionStatus::Ok => 0,
        ExtractionStatus::Encrypted => 1,
        ExtractionStatus::Malformed => 2,
        ExtractionStatus::Unsupported => 3,
        ExtractionStatus::TooLarge => 4,
        ExtractionStatus::Empty => 5,
        ExtractionStatus::TimedOut => 6,
        ExtractionStatus::IsolationUnavailable => 7,
    }
}

fn byte_to_status(byte: u8) -> Option<ExtractionStatus> {
    match byte {
        0 => Some(ExtractionStatus::Ok),
        1 => Some(ExtractionStatus::Encrypted),
        2 => Some(ExtractionStatus::Malformed),
        3 => Some(ExtractionStatus::Unsupported),
        4 => Some(ExtractionStatus::TooLarge),
        5 => Some(ExtractionStatus::Empty),
        6 => Some(ExtractionStatus::TimedOut),
        7 => Some(ExtractionStatus::IsolationUnavailable),
        _ => None,
    }
}

fn encode_str(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
}

fn decode_str(cur: &mut &[u8], max_len: usize) -> Option<String> {
    let (len_bytes, rest) = cur.split_at_checked(4)?;
    let len = u32::from_le_bytes(len_bytes.try_into().ok()?) as usize;
    if len > max_len {
        return None;
    }
    let (data, rest) = rest.split_at_checked(len)?;
    *cur = rest;
    std::str::from_utf8(data).ok().map(str::to_owned)
}

fn encode_document_request(ext: &str, bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(1 + 4 + ext.len() + 4 + bytes.len());
    out.push(OPCODE_DOCUMENT);
    encode_str(&mut out, ext);
    out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(bytes);
    out
}

fn decode_document_response(frame: &[u8]) -> Option<DocumentExtraction> {
    let (&status_byte, mut cur) = frame.split_first()?;
    let status = byte_to_status(status_byte)?;
    let (&flags, rest) = cur.split_first()?;
    cur = rest;
    let complete = (flags & 1) != 0;
    let excerpt_truncated = (flags & 2) != 0;
    let part_label = decode_str(&mut cur, 128)?;
    let detail = decode_str(&mut cur, 512)?;
    let text = decode_str(&mut cur, MAX_EXCERPT_BYTES)?;
    if !cur.is_empty() {
        return None;
    }
    Some(DocumentExtraction {
        status,
        part_label,
        complete,
        excerpt_truncated,
        text,
        detail,
    })
}

fn encode_document_response(res: &DocumentExtraction) -> Vec<u8> {
    let mut out =
        Vec::with_capacity(2 + 16 + res.part_label.len() + res.detail.len() + res.text.len());
    out.push(status_to_byte(res.status));
    let mut flags = 0u8;
    if res.complete {
        flags |= 1;
    }
    if res.excerpt_truncated {
        flags |= 2;
    }
    out.push(flags);
    encode_str(&mut out, &res.part_label);
    encode_str(&mut out, &res.detail);
    encode_str(&mut out, &res.text);
    out
}

fn truncate_utf8(s: &str, max_bytes: usize) -> (&str, bool) {
    if s.len() <= max_bytes {
        return (s, false);
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    (&s[..end], true)
}

fn result_simple(status: ExtractionStatus, part_label: &str, detail: &str) -> DocumentExtraction {
    DocumentExtraction {
        status,
        part_label: part_label.to_owned(),
        complete: false,
        excerpt_truncated: false,
        text: String::new(),
        detail: detail.to_owned(),
    }
}

/// Pure, safe document extraction with zero filesystem or network calls.
/// Strips all presentation headings so literal content matching never hits
/// synthetic headers like `"First slide"` or `"PDF text excerpt"`.
pub fn extract_bytes(ext: &str, data: &[u8]) -> DocumentExtraction {
    if data.len() > MAX_DOC_BYTES {
        return result_simple(
            ExtractionStatus::TooLarge,
            "",
            "Document exceeds the 8 MiB extraction limit.",
        );
    }
    let ext = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => extract_pdf(data),
        "docx" | "pptx" | "xlsx" | "odt" | "ods" | "odp" => extract_office(&ext, data),
        _ => result_simple(
            ExtractionStatus::Unsupported,
            "",
            "Unsupported document format.",
        ),
    }
}

fn find_bytes(data: &[u8], needle: &[u8]) -> Option<usize> {
    data.windows(needle.len()).position(|w| w == needle)
}

fn extract_pdf(data: &[u8]) -> DocumentExtraction {
    const LABEL: &str = "PDF text excerpt";
    if !data.starts_with(b"%PDF-") || !data.trim_ascii_end().ends_with(b"%%EOF") {
        return result_simple(
            ExtractionStatus::Malformed,
            LABEL,
            "Invalid PDF header or missing EOF marker.",
        );
    }
    if find_bytes(data, b"/Encrypt").is_some() {
        return result_simple(
            ExtractionStatus::Encrypted,
            LABEL,
            "Encrypted PDF files cannot be scanned.",
        );
    }
    let mut rest = data;
    let mut budget = MAX_EXPANDED_BYTES;
    let mut text = String::new();
    let mut stream_limit_hit = false;
    for i in 0..128 {
        let Some(at) = find_bytes(rest, b"stream") else {
            break;
        };
        if i == 127 {
            stream_limit_hit = true;
        }
        let dictionary = rest[..at].trim_ascii_end();
        let body = &rest[at + 6..];
        let Some(body) = body
            .strip_prefix(b"\r\n")
            .or_else(|| body.strip_prefix(b"\n"))
        else {
            return result_simple(
                ExtractionStatus::Malformed,
                LABEL,
                "Malformed PDF stream delimiter.",
            );
        };
        let Some(end) = find_bytes(body, b"endstream") else {
            return result_simple(
                ExtractionStatus::Malformed,
                LABEL,
                "Unterminated PDF stream.",
            );
        };
        rest = &body[end + 9..];
        if !dictionary.ends_with(b">>") || find_bytes(dictionary, b"/Image").is_some() {
            continue;
        }
        let stream = &body[..end];
        let mut inflated = Vec::new();
        let decoded = if find_bytes(dictionary, b"/Filter").is_none() {
            stream
        } else if find_bytes(dictionary, b"/FlateDecode").is_some() {
            if flate2::read::ZlibDecoder::new(stream)
                .take(budget as u64 + 1)
                .read_to_end(&mut inflated)
                .is_err()
            {
                return result_simple(
                    ExtractionStatus::Malformed,
                    LABEL,
                    "Corrupt compressed PDF stream.",
                );
            }
            if inflated.len() > budget {
                return result_simple(
                    ExtractionStatus::TooLarge,
                    LABEL,
                    "Expanded PDF stream exceeds 1 MiB limit.",
                );
            }
            &inflated
        } else {
            continue;
        };
        let Some(next_budget) = budget.checked_sub(decoded.len()) else {
            return result_simple(
                ExtractionStatus::TooLarge,
                LABEL,
                "Expanded PDF content exceeds 1 MiB limit.",
            );
        };
        budget = next_budget;
        if let Ok(operators) = std::str::from_utf8(decoded)
            && !extract_pdf_operators(operators, &mut text)
        {
            return result_simple(
                ExtractionStatus::Malformed,
                LABEL,
                "Malformed PDF text operator block.",
            );
        }
        if text.len() >= MAX_EXCERPT_BYTES {
            stream_limit_hit = true;
            break;
        }
    }
    if text.trim().is_empty() {
        return result_simple(
            ExtractionStatus::Empty,
            LABEL,
            "No extractable literal text found (file may be image-only or use unsupported encoding).",
        );
    }
    let (excerpt, cut) = truncate_utf8(&text, MAX_EXCERPT_BYTES);
    DocumentExtraction {
        status: ExtractionStatus::Ok,
        part_label: LABEL.to_owned(),
        complete: false, // Literal Tj/TJ stream excerpt cannot guarantee complete PDF coverage.
        excerpt_truncated: cut || stream_limit_hit,
        text: excerpt.to_owned(),
        detail: String::new(),
    }
}

fn extract_pdf_operators(operators: &str, text: &mut String) -> bool {
    let mut rest = operators;
    while let Some((_, block)) = rest.split_once("BT") {
        let Some((body, next)) = block.split_once("ET") else {
            return false;
        };
        rest = next;
        let mut chars = body.chars();
        let mut pending = String::new();
        while let Some(ch) = chars.next() {
            match ch {
                '(' => {
                    let mut depth = 1usize;
                    while depth > 0 {
                        let Some(next_ch) = chars.next() else {
                            return false;
                        };
                        let glyph = match next_ch {
                            '\\' => {
                                let Some(esc) = chars.next() else {
                                    return false;
                                };
                                match esc {
                                    'n' | 'r' => '\n',
                                    't' => '\t',
                                    other => other,
                                }
                            }
                            '(' => {
                                depth += 1;
                                '('
                            }
                            ')' => {
                                depth -= 1;
                                if depth == 0 {
                                    break;
                                }
                                ')'
                            }
                            other => other,
                        };
                        if glyph == '\n' || !glyph.is_control() {
                            pending.push(glyph);
                        }
                    }
                }
                'T' if matches!(chars.as_str().as_bytes().first(), Some(b'j' | b'J')) => {
                    text.push_str(&pending);
                    text.push('\n');
                    pending.clear();
                    if text.len() > MAX_EXCERPT_BYTES {
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    true
}

fn extract_office(ext: &str, data: &[u8]) -> DocumentExtraction {
    let (entry, label) = match ext {
        "docx" => ("word/document.xml", "Main document body"),
        "xlsx" => ("xl/sharedStrings.xml", "Shared strings"),
        "pptx" => ("ppt/slides/slide1.xml", "First slide"),
        _ => ("content.xml", "Document content"),
    };
    if data.starts_with(OLE2_MAGIC) {
        return result_simple(
            ExtractionStatus::Encrypted,
            label,
            "Encrypted or legacy binary Office document cannot be scanned.",
        );
    }
    // Validate EOCD before ZipArchive allocates its central directory table.
    let start = data.len().saturating_sub(65_535 + 22);
    let Some(rel) = data[start..].windows(4).rposition(|v| v == b"PK\x05\x06") else {
        return result_simple(
            ExtractionStatus::Malformed,
            label,
            "Missing ZIP end-of-central-directory record.",
        );
    };
    let at = start + rel;
    let Some(end) = data.get(at..at + 22) else {
        return result_simple(ExtractionStatus::Malformed, label, "Truncated ZIP trailer.");
    };
    let short = |n: usize| usize::from(u16::from_le_bytes([end[n], end[n + 1]]));
    let count = short(10);
    if short(4) != 0
        || short(6) != 0
        || short(8) != count
        || at + 22 + short(20) != data.len()
        || data
            .get(at.saturating_sub(20)..)
            .is_some_and(|p| p.starts_with(b"PK\x06\x07"))
    {
        return result_simple(
            ExtractionStatus::Unsupported,
            label,
            "Split, trailing-data, or ZIP64 Office archives are unsupported.",
        );
    }
    if count > MAX_ENTRIES {
        return result_simple(
            ExtractionStatus::TooLarge,
            label,
            "Archive exceeds the 4,096-entry limit.",
        );
    }
    let Ok(mut archive) = ZipArchive::new(Cursor::new(data)) else {
        return result_simple(
            ExtractionStatus::Malformed,
            label,
            "Corrupt Office ZIP container.",
        );
    };
    if archive.len() != count {
        return result_simple(
            ExtractionStatus::Malformed,
            label,
            "Archive directory count mismatch.",
        );
    }
    let has_extra_parts = match ext {
        "pptx" => (0..archive.len()).any(|i| {
            archive.name_for_index(i).is_some_and(|n| {
                (n.starts_with("ppt/slides/slide") && n != "ppt/slides/slide1.xml")
                    || n.starts_with("ppt/notesSlides/")
                    || n.starts_with("ppt/comments/")
            })
        }),
        "docx" => (0..archive.len()).any(|i| {
            archive.name_for_index(i).is_some_and(|n| {
                n.starts_with("word/header")
                    || n.starts_with("word/footer")
                    || n.starts_with("word/comment")
                    || n.starts_with("word/footnote")
                    || n.starts_with("word/endnote")
            })
        }),
        "xlsx" => true,
        "odt" | "ods" | "odp" => {
            (0..archive.len()).any(|i| archive.name_for_index(i) == Some("styles.xml"))
        }
        _ => false,
    };
    let member = match archive.by_name(entry) {
        Ok(m) => m,
        Err(zip::result::ZipError::UnsupportedArchive(msg)) if msg.contains("Password") => {
            return result_simple(
                ExtractionStatus::Encrypted,
                label,
                "Encrypted Office document cannot be scanned.",
            );
        }
        Err(zip::result::ZipError::FileNotFound) => {
            return result_simple(
                ExtractionStatus::Empty,
                label,
                "Document contains no supported text XML part.",
            );
        }
        Err(_) => {
            return result_simple(
                ExtractionStatus::Malformed,
                label,
                "Could not open document XML member.",
            );
        }
    };
    if member.encrypted() {
        return result_simple(
            ExtractionStatus::Encrypted,
            label,
            "Encrypted Office document member cannot be scanned.",
        );
    }
    let declared = member.size();
    if declared > MAX_EXPANDED_BYTES as u64 {
        return result_simple(
            ExtractionStatus::TooLarge,
            label,
            "Expanded XML member exceeds the 1 MiB limit.",
        );
    }
    let mut xml = String::new();
    if member
        .take(MAX_EXPANDED_BYTES as u64 + 1)
        .read_to_string(&mut xml)
        .is_err()
    {
        return result_simple(
            ExtractionStatus::Malformed,
            label,
            "Could not decode document XML as UTF-8.",
        );
    }
    if xml.len() as u64 > MAX_EXPANDED_BYTES as u64 {
        return result_simple(
            ExtractionStatus::TooLarge,
            label,
            "Expanded XML member exceeds the 1 MiB limit.",
        );
    }
    if xml.len() as u64 != declared {
        return result_simple(
            ExtractionStatus::Malformed,
            label,
            "Document XML size does not match archive header.",
        );
    }
    let Some(text) = parse_office_xml(&xml, entry == "content.xml") else {
        return result_simple(
            ExtractionStatus::Malformed,
            label,
            "Unsupported or malformed document XML (DOCTYPE and deep nesting are rejected).",
        );
    };
    if text.trim().is_empty() {
        return result_simple(
            ExtractionStatus::Empty,
            label,
            "No extractable text found in document.",
        );
    }
    let (excerpt, cut) = truncate_utf8(&text, MAX_EXCERPT_BYTES);
    DocumentExtraction {
        status: ExtractionStatus::Ok,
        part_label: label.to_owned(),
        complete: !cut && !has_extra_parts,
        excerpt_truncated: cut,
        text: excerpt.to_owned(),
        detail: String::new(),
    }
}

fn parse_office_xml(xml: &str, open_document: bool) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    let mut result = String::new();
    let mut depth = 0usize;
    let mut active_depths: Vec<usize> = Vec::new();
    loop {
        match reader.read_event().ok()? {
            Event::DocType(_) => return None,
            Event::Start(start) => {
                depth += 1;
                if depth > 96 {
                    return None;
                }
                if start.local_name().as_ref() == b"t"
                    || open_document && matches!(start.local_name().as_ref(), b"p" | b"h")
                {
                    active_depths.push(depth);
                }
            }
            Event::End(end) => {
                if active_depths.last() == Some(&depth) {
                    active_depths.pop();
                }
                depth = depth.checked_sub(1)?;
                if matches!(end.local_name().as_ref(), b"p" | b"h" | b"si") {
                    result.push('\n');
                }
            }
            Event::Text(text) if !active_depths.is_empty() => result.push_str(&text.decode().ok()?),
            Event::CData(text) if !active_depths.is_empty() => {
                result.push_str(std::str::from_utf8(text.as_ref()).ok()?)
            }
            Event::GeneralRef(entity) if !active_depths.is_empty() => {
                let name = entity.decode().ok()?;
                let escaped = format!("&{name};");
                result.push_str(&quick_xml::escape::unescape(&escaped).ok()?);
            }
            Event::Empty(tag) if tag.local_name().as_ref() == b"br" => result.push('\n'),
            Event::Empty(tag) if tag.local_name().as_ref() == b"tab" => result.push('\t'),
            Event::Eof => return (depth == 0).then_some(result),
            _ => {}
        }
    }
}

/// Entry point for `ffinder.exe extract-worker`. Verifies both stdin and stdout
/// are anonymous/named pipes (never interactive console or redirected file) and
/// fails closed otherwise.
pub fn run_worker() -> i32 {
    // SAFETY: GetStdHandle returns borrowed process standard handles.
    let (stdin_h, stdout_h) = unsafe {
        (
            GetStdHandle(STD_INPUT_HANDLE),
            GetStdHandle(STD_OUTPUT_HANDLE),
        )
    };
    if stdin_h.is_null()
        || stdin_h == INVALID_HANDLE_VALUE
        || stdout_h.is_null()
        || stdout_h == INVALID_HANDLE_VALUE
    {
        return 2;
    }
    // SAFETY: both handles were checked non-null and valid above.
    let (in_type, out_type) = unsafe { (GetFileType(stdin_h), GetFileType(stdout_h)) };
    if in_type != FILE_TYPE_PIPE || out_type != FILE_TYPE_PIPE {
        return 2;
    }
    let mut stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();
    let Ok(req) = read_bounded_frame(&mut stdin, MAX_FRAME_REQUEST_BYTES) else {
        return 3;
    };
    let Some((&opcode, mut cur)) = req.split_first() else {
        return 4;
    };
    let response = match opcode {
        OPCODE_DOCUMENT => {
            let Some(ext) = decode_str(&mut cur, 32) else {
                return 5;
            };
            let Some((len_bytes, data)) = cur.split_at_checked(4) else {
                return 5;
            };
            let Ok(data_len) = len_bytes.try_into().map(u32::from_le_bytes) else {
                return 5;
            };
            if data.len() != data_len as usize || data.len() > MAX_DOC_BYTES {
                return 5;
            }
            encode_document_response(&extract_bytes(&ext, data))
        }
        OPCODE_LNK => {
            let Some((len_bytes, data)) = cur.split_at_checked(4) else {
                return 5;
            };
            let Ok(data_len) = len_bytes.try_into().map(u32::from_le_bytes) else {
                return 5;
            };
            if data.len() != data_len as usize || data.len() > MAX_LNK_BYTES {
                return 5;
            }
            encode_lnk_response(parse_lnk_local_target(data))
        }
        OPCODE_IMAGE_FINGERPRINT => {
            let Some((len_bytes, data)) = cur.split_at_checked(4) else {
                return 5;
            };
            let Ok(data_len) = len_bytes.try_into().map(u32::from_le_bytes) else {
                return 5;
            };
            if data.len() != data_len as usize || data.len() > MAX_IMAGE_INPUT_BYTES {
                return 5;
            }
            encode_image_response(fingerprint_image_bytes(data))
        }
        OPCODE_ZIP_INSPECT => {
            let Some((len_bytes, rest)) = cur.split_at_checked(8) else {
                return 5;
            };
            let file_len = u64::from_le_bytes(len_bytes.try_into().unwrap());
            let Some((&ro_byte, tail)) = rest.split_first() else {
                return 5;
            };
            if !tail.is_empty() || ro_byte > 1 || file_len >= crate::archives::MAX_RAW_ARCHIVE_BYTES
            {
                return 5;
            }
            let mut reader = PipeRangeReader::new(&mut stdin, &mut stdout, file_len);
            let parsed =
                crate::archives::parse_zip(&mut reader, ro_byte == 1).map(|p| p.to_listing());
            let mut frame = Vec::new();
            frame.push(FRAME_RESULT);
            frame.extend_from_slice(&encode_archive_listing_response(parsed));
            if write_bounded_frame(&mut stdout, &frame, MAX_FRAME_RESPONSE_BYTES).is_err() {
                return 7;
            }
            return 0;
        }
        OPCODE_ZIP_VERIFY => {
            let Some((len_bytes, rest)) = cur.split_at_checked(8) else {
                return 5;
            };
            let file_len = u64::from_le_bytes(len_bytes.try_into().unwrap());
            let Some((&ro_byte, rest)) = rest.split_first() else {
                return 5;
            };
            let Some((bud_bytes, rest)) = rest.split_at_checked(8) else {
                return 5;
            };
            let budget = u64::from_le_bytes(bud_bytes.try_into().unwrap());
            let Some((cnt_bytes, mut rest)) = rest.split_at_checked(4) else {
                return 5;
            };
            let count = u32::from_le_bytes(cnt_bytes.try_into().unwrap()) as usize;
            if ro_byte > 1
                || count > MAX_ENTRIES
                || rest.len() != count * 4
                || file_len >= crate::archives::MAX_RAW_ARCHIVE_BYTES
            {
                return 5;
            }
            let mut ordinals = Vec::with_capacity(count);
            for _ in 0..count {
                let (o, tail) = rest.split_at_checked(4).unwrap();
                ordinals.push(u32::from_le_bytes(o.try_into().unwrap()));
                rest = tail;
            }
            let mut reader = PipeRangeReader::new(&mut stdin, &mut stdout, file_len);
            let report = crate::archives::verify_zip(&mut reader, ro_byte == 1, &ordinals, budget);
            let mut frame = Vec::new();
            frame.push(FRAME_RESULT);
            frame.extend_from_slice(&encode_integrity_response(&report));
            if write_bounded_frame(&mut stdout, &frame, MAX_FRAME_RESPONSE_BYTES).is_err() {
                return 7;
            }
            return 0;
        }
        OPCODE_ZIP_EXTRACT_MEMBER => {
            let Some((len_bytes, rest)) = cur.split_at_checked(8) else {
                return 5;
            };
            let file_len = u64::from_le_bytes(len_bytes.try_into().unwrap());
            let Some((ord_bytes, rest)) = rest.split_at_checked(4) else {
                return 5;
            };
            let ordinal = u32::from_le_bytes(ord_bytes.try_into().unwrap());
            let Some((bud_bytes, tail)) = rest.split_at_checked(8) else {
                return 5;
            };
            let max_bytes = u64::from_le_bytes(bud_bytes.try_into().unwrap());
            if !tail.is_empty() || file_len >= crate::archives::MAX_RAW_ARCHIVE_BYTES {
                return 5;
            }
            let stdout_cell = std::cell::RefCell::new(&mut stdout);
            let mut reader = PipeRangeReader::new_shared(&mut stdin, &stdout_cell, file_len);
            let res: Result<(u64, u32, u64, u32), String> = (|| {
                let parsed = crate::archives::parse_zip(&mut reader, false)?;
                let entry = parsed
                    .entries
                    .get(ordinal as usize)
                    .ok_or("Requested archive member ordinal does not exist.")?;
                if entry.unsupported_reason.is_some() {
                    return Err(entry
                        .unsupported_reason
                        .clone()
                        .unwrap_or_else(|| "Unsupported archive member.".into()));
                }
                let mut budget = max_bytes.min(crate::archives::MAX_JOB_EXPANDED_BYTES);
                let mut hasher = crc32fast::Hasher::new();
                let actual_size =
                    crate::archives::stream_member(&mut reader, entry, &mut budget, |chunk| {
                        hasher.update(chunk);
                        let mut data_frame = Vec::with_capacity(1 + chunk.len());
                        data_frame.push(FRAME_DATA_CHUNK);
                        data_frame.extend_from_slice(chunk);
                        let mut out = stdout_cell.borrow_mut();
                        write_bounded_frame(&mut **out, &data_frame, MAX_FRAME_RESPONSE_BYTES)
                            .map_err(|_| "Worker pipe closed during member extraction.".to_owned())
                    })?;
                Ok((
                    entry.uncompressed_size,
                    entry.crc32,
                    actual_size,
                    hasher.finalize(),
                ))
            })();
            let mut frame = Vec::new();
            frame.push(FRAME_RESULT);
            match res {
                Ok((exp_sz, exp_crc, act_sz, act_crc)) => {
                    frame.push(0);
                    frame.extend_from_slice(&exp_sz.to_le_bytes());
                    frame.extend_from_slice(&exp_crc.to_le_bytes());
                    frame.extend_from_slice(&act_sz.to_le_bytes());
                    frame.extend_from_slice(&act_crc.to_le_bytes());
                }
                Err(msg) => {
                    frame.push(1);
                    encode_str(&mut frame, &msg);
                }
            }
            if write_bounded_frame(
                &mut **stdout_cell.borrow_mut(),
                &frame,
                MAX_FRAME_RESPONSE_BYTES,
            )
            .is_err()
            {
                return 7;
            }
            return 0;
        }
        OPCODE_IMAGE_CONVERT => {
            let Some((&fmt_b, rest)) = cur.split_first() else {
                return 5;
            };
            let Some((&quality, rest)) = rest.split_first() else {
                return 5;
            };
            let Some((matte_b, rest)) = rest.split_at_checked(3) else {
                return 5;
            };
            let Some((len_b, data)) = rest.split_at_checked(4) else {
                return 5;
            };
            let data_len = u32::from_le_bytes(len_b.try_into().unwrap()) as usize;
            if data.len() != data_len || data.len() > MAX_IMAGE_INPUT_BYTES {
                return 5;
            }
            let matte = [matte_b[0], matte_b[1], matte_b[2]];
            encode_bytes_result(convert_image_bytes(data, fmt_b, quality, matte))
        }
        OPCODE_IMAGES_TO_PDF => {
            let Some((cnt_b, mut rest)) = cur.split_at_checked(4) else {
                return 5;
            };
            let count = u32::from_le_bytes(cnt_b.try_into().unwrap()) as usize;
            if count == 0 || count > MAX_PDF_INPUT_IMAGES {
                return 5;
            }
            let mut images = Vec::with_capacity(count);
            let mut total = 0usize;
            for _ in 0..count {
                let Some((len_b, tail)) = rest.split_at_checked(4) else {
                    return 5;
                };
                let len = u32::from_le_bytes(len_b.try_into().unwrap()) as usize;
                let Some((img, tail)) = tail.split_at_checked(len) else {
                    return 5;
                };
                total = total.saturating_add(len);
                if total > MAX_PDF_BATCH_BYTES {
                    return 5;
                }
                images.push(img);
                rest = tail;
            }
            if !rest.is_empty() {
                return 5;
            }
            encode_bytes_result(build_images_pdf_bytes(&images))
        }
        OPCODE_PDF_VERIFY => {
            let Some((pages_b, rest)) = cur.split_at_checked(4) else {
                return 5;
            };
            let expected_pages = u32::from_le_bytes(pages_b.try_into().unwrap()) as usize;
            let Some((len_b, data)) = rest.split_at_checked(4) else {
                return 5;
            };
            let len = u32::from_le_bytes(len_b.try_into().unwrap()) as usize;
            if data.len() != len || data.len() > MAX_FRAME_RESPONSE_BYTES {
                return 5;
            }
            match verify_pdf_bytes(data, expected_pages) {
                Ok(()) => vec![0],
                Err(msg) => {
                    let mut out = vec![1];
                    encode_str(&mut out, msg);
                    out
                }
            }
        }
        _ => return 6,
    };
    if write_bounded_frame(&mut stdout, &response, MAX_FRAME_RESPONSE_BYTES).is_err() {
        return 7;
    }
    0
}

pub(crate) struct AttrList {
    buffer: Vec<u64>,
    initialized: bool,
}

impl AttrList {
    pub(crate) fn new_handle_list(handles: &[HANDLE]) -> Result<Self, String> {
        let mut size = 0usize;
        // SAFETY: first call queries the required byte size.
        unsafe { InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size) };
        if size == 0 {
            return Err("Could not size process handle allowlist.".into());
        }
        let words = size.div_ceil(size_of::<u64>());
        let mut buffer = vec![0u64; words];
        // SAFETY: aligned buffer has at least `size` bytes.
        if unsafe { InitializeProcThreadAttributeList(buffer.as_mut_ptr().cast(), 1, 0, &mut size) }
            == 0
        {
            return Err("Could not initialize process handle allowlist.".into());
        }
        let mut list = Self {
            buffer,
            initialized: true,
        };
        // SAFETY: list is initialized, handles slice stays valid through launch.
        if unsafe {
            UpdateProcThreadAttribute(
                list.buffer.as_mut_ptr().cast(),
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                handles.as_ptr().cast(),
                size_of_val(handles),
                null_mut(),
                null(),
            )
        } == 0
        {
            return Err("Could not apply process handle allowlist.".into());
        }
        Ok(list)
    }

    pub(crate) fn as_ptr(&mut self) -> *mut std::ffi::c_void {
        self.buffer.as_mut_ptr().cast()
    }
}

impl Drop for AttrList {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: initialized exactly once in new_handle_list.
            unsafe { DeleteProcThreadAttributeList(self.buffer.as_mut_ptr().cast()) };
        }
    }
}

pub(crate) fn create_pipe_pair() -> Result<(OwnedHandle, OwnedHandle), String> {
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let mut read_h: HANDLE = null_mut();
    let mut write_h: HANDLE = null_mut();
    // SAFETY: valid output pointers and initialized SECURITY_ATTRIBUTES.
    if unsafe { CreatePipe(&mut read_h, &mut write_h, &sa, 0) } == 0 {
        return Err("Could not create private worker pipe.".into());
    }
    // SAFETY: freshly created distinct Win32 handles owned once.
    Ok(unsafe {
        (
            OwnedHandle::from_raw_handle(read_h),
            OwnedHandle::from_raw_handle(write_h),
        )
    })
}

pub(crate) fn create_worker_job() -> Result<OwnedHandle, String> {
    // SAFETY: anonymous job object with default security.
    let job = unsafe { CreateJobObjectW(null(), null()) };
    if job.is_null() {
        return Err("Could not create worker job object.".into());
    }
    // SAFETY: newly created job handle owned once.
    let job = unsafe { OwnedHandle::from_raw_handle(job) };
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
        | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
    limits.BasicLimitInformation.ActiveProcessLimit = 1;
    limits.ProcessMemoryLimit = WORKER_MEMORY_LIMIT_BYTES;
    // SAFETY: job is live and limits struct matches stated size.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        )
    } == 0
    {
        return Err("Could not apply worker memory and process limits.".into());
    }
    let ui_limits = JOBOBJECT_BASIC_UI_RESTRICTIONS {
        UIRestrictionsClass: JOB_OBJECT_UILIMIT_ALL,
    };
    // SAFETY: job is live and ui_limits matches stated size.
    if unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectBasicUIRestrictions,
            (&ui_limits as *const JOBOBJECT_BASIC_UI_RESTRICTIONS).cast(),
            size_of::<JOBOBJECT_BASIC_UI_RESTRICTIONS>() as u32,
        )
    } == 0
    {
        return Err("Could not apply worker UI restrictions.".into());
    }
    Ok(job)
}

struct LocalSid(PSID);
impl LocalSid {
    fn from_sddl(sddl: &str) -> Result<Self, String> {
        let w = wide_null(sddl);
        let mut sid: PSID = null_mut();
        // SAFETY: w is NUL-terminated and sid receives the allocated SID.
        if unsafe { ConvertStringSidToSidW(w.as_ptr(), &mut sid) } == 0 || sid.is_null() {
            return Err("Could not construct restricted security identifier.".into());
        }
        Ok(Self(sid))
    }
}
impl Drop for LocalSid {
    fn drop(&mut self) {
        // SAFETY: allocated by ConvertStringSidToSidW and owned once.
        unsafe { LocalFree(self.0) };
    }
}

pub(crate) fn create_restricted_token() -> Result<OwnedHandle, String> {
    let mut current: HANDLE = null_mut();
    // SAFETY: GetCurrentProcess returns pseudo-handle, current is valid output.
    if unsafe {
        OpenProcessToken(
            GetCurrentProcess(),
            TOKEN_DUPLICATE | TOKEN_QUERY | TOKEN_ASSIGN_PRIMARY | TOKEN_ADJUST_DEFAULT,
            &mut current,
        )
    } == 0
    {
        return Err("Could not open current process token.".into());
    }
    // SAFETY: newly returned token handle owned once.
    let current = unsafe { OwnedHandle::from_raw_handle(current) };
    // Lower Mandatory Integrity Level to Low (S-1-16-4096) and strip privileges
    // via DISABLE_MAX_PRIVILEGE. (`WRITE_RESTRICTED` with S-1-5-12 caused
    // STATUS_DLL_INIT_FAILED 0xc0000142 on Windows because ffinder.exe links
    // user32.dll through eframe/wgpu; Low IL blocks writes/IPC to Medium objects.)
    let mut restricted: HANDLE = null_mut();
    // SAFETY: current is valid; DISABLE_MAX_PRIVILEGE strips privileges.
    if unsafe {
        CreateRestrictedToken(
            current.as_raw_handle(),
            DISABLE_MAX_PRIVILEGE,
            0,
            null(),
            0,
            null(),
            0,
            null(),
            &mut restricted,
        )
    } == 0
    {
        return Err("Could not create restricted worker token.".into());
    }
    // SAFETY: freshly created restricted token owned once.
    let restricted = unsafe { OwnedHandle::from_raw_handle(restricted) };
    let low_sid = LocalSid::from_sddl("S-1-16-4096")?;
    // SAFETY: GetLengthSid is called on a valid SID allocated by ConvertStringSidToSidW.
    let sid_len = unsafe { GetLengthSid(low_sid.0) } as usize;
    let total_len = size_of::<TOKEN_MANDATORY_LABEL>() + sid_len;
    let mut buf = vec![0u64; total_len.div_ceil(size_of::<u64>())];
    let base = buf.as_mut_ptr().cast::<u8>();
    // SAFETY: contiguous aligned buffer holds TOKEN_MANDATORY_LABEL followed by the SID bytes.
    unsafe {
        let sid_dst = base.add(size_of::<TOKEN_MANDATORY_LABEL>());
        std::ptr::copy_nonoverlapping(low_sid.0.cast::<u8>(), sid_dst, sid_len);
        let tml = base.cast::<TOKEN_MANDATORY_LABEL>();
        *tml = TOKEN_MANDATORY_LABEL {
            Label: SID_AND_ATTRIBUTES {
                Sid: sid_dst.cast(),
                Attributes: SE_GROUP_INTEGRITY,
            },
        };
        if SetTokenInformation(
            restricted.as_raw_handle(),
            TokenIntegrityLevel,
            base.cast(),
            total_len as u32,
        ) == 0
        {
            return Err("Could not lower worker token integrity level.".into());
        }
    }
    Ok(restricted)
}

pub(crate) fn minimal_env_block() -> (Vec<u16>, Vec<u16>) {
    let sys_root = std::env::var("SystemRoot")
        .or_else(|_| std::env::var("WINDIR"))
        .unwrap_or_else(|_| r"C:\Windows".into());
    let env_str = format!("SystemRoot={sys_root}\0WINDIR={sys_root}\0\0");
    let env_w: Vec<u16> = std::ffi::OsStr::new(&env_str).encode_wide().collect();
    let cwd = format!(r"{sys_root}\System32");
    let cwd_w = wide_null(&cwd);
    (env_w, cwd_w)
}

/// Runs the restricted `extract-worker` child with a custom `exe` path and
/// deadline, returning the raw bounded response frame or a status error.
pub fn run_restricted_worker(
    exe: &Path,
    request_frame: &[u8],
    deadline: Duration,
    cancel: &AtomicBool,
) -> Result<Vec<u8>, (ExtractionStatus, String)> {
    if cancel.load(Ordering::Relaxed) {
        return Err((ExtractionStatus::TimedOut, "Extraction cancelled.".into()));
    }
    if request_frame.is_empty() || request_frame.len() > MAX_FRAME_REQUEST_BYTES {
        return Err((
            ExtractionStatus::TooLarge,
            "Extraction request exceeds frame limit.".into(),
        ));
    }
    let fail_iso = |msg: String| (ExtractionStatus::IsolationUnavailable, msg);
    let (child_in, parent_in) = create_pipe_pair().map_err(fail_iso)?;
    let (parent_out, child_out) = create_pipe_pair().map_err(fail_iso)?;
    // SAFETY: parent pipe ends must never be inherited by the child.
    unsafe {
        if SetHandleInformation(parent_in.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) == 0
            || SetHandleInformation(parent_out.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) == 0
        {
            return Err(fail_iso("Could not secure parent worker pipes.".into()));
        }
    }
    let nul_sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let nul_name = wide_null(r"\\.\NUL");
    // SAFETY: NUL device handle used solely to discard child stderr safely.
    let nul_raw = unsafe {
        CreateFileW(
            nul_name.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &nul_sa,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if nul_raw == INVALID_HANDLE_VALUE || nul_raw.is_null() {
        return Err(fail_iso("Could not open NUL stderr handle.".into()));
    }
    // SAFETY: freshly created handle owned once.
    let nul_err = unsafe { OwnedHandle::from_raw_handle(nul_raw) };
    let restricted_token = create_restricted_token().map_err(fail_iso)?;
    let job = create_worker_job().map_err(fail_iso)?;
    let handles = [
        child_in.as_raw_handle(),
        child_out.as_raw_handle(),
        nul_err.as_raw_handle(),
    ];
    let mut attrs = AttrList::new_handle_list(&handles).map_err(fail_iso)?;
    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = child_in.as_raw_handle();
    si.StartupInfo.hStdOutput = child_out.as_raw_handle();
    si.StartupInfo.hStdError = nul_err.as_raw_handle();
    si.lpAttributeList = attrs.as_ptr();
    let exe_units: Vec<u16> = exe.as_os_str().encode_wide().collect();
    let mut exe_w = exe_units.clone();
    exe_w.push(0);
    let mut cmd_w = Vec::with_capacity(exe_units.len() + WORKER_ARG.len() + 6);
    cmd_w.push(u16::from(b'"'));
    cmd_w.extend_from_slice(&exe_units);
    cmd_w.push(u16::from(b'"'));
    cmd_w.push(u16::from(b' '));
    cmd_w.extend(WORKER_ARG.encode_utf16());
    cmd_w.push(0);
    let (env_w, cwd_w) = minimal_env_block();
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let flags = CREATE_SUSPENDED
        | CREATE_NO_WINDOW
        | CREATE_UNICODE_ENVIRONMENT
        | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: fail closed if CreateProcessAsUserW rejects restricted launch.
    let ok = unsafe {
        CreateProcessAsUserW(
            restricted_token.as_raw_handle(),
            exe_w.as_ptr(),
            cmd_w.as_mut_ptr(),
            null(),
            null(),
            1,
            flags,
            env_w.as_ptr().cast(),
            cwd_w.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        )
    };
    if ok == 0 {
        return Err(fail_iso(
            "Restricted worker could not be started safely.".into(),
        ));
    }
    // SAFETY: pi contains two newly created handles owned once.
    let process = unsafe { OwnedHandle::from_raw_handle(pi.hProcess) };
    let thread = unsafe { OwnedHandle::from_raw_handle(pi.hThread) };
    // Assign to Job Object before resuming the primary thread.
    // SAFETY: both handles are valid and process is suspended.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) } == 0 {
        // SAFETY: terminate suspended process before closing.
        unsafe { TerminateProcess(process.as_raw_handle(), 1) };
        return Err(fail_iso("Could not assign worker to job object.".into()));
    }
    // Drop child ends in parent immediately so EOF propagates cleanly.
    drop(child_in);
    drop(child_out);
    drop(nul_err);
    drop(attrs);
    // SAFETY: process is safely inside the Job Object; resume primary thread.
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
        return Err(fail_iso("Could not resume worker thread.".into()));
    }
    drop(thread);

    let mut writer_file = std::fs::File::from(parent_in);
    let mut reader_file = std::fs::File::from(parent_out);
    let payload = request_frame.to_vec();
    let writer = std::thread::Builder::new()
        .name("extract-write".into())
        .spawn(move || {
            let res = write_bounded_frame(&mut writer_file, &payload, MAX_FRAME_REQUEST_BYTES);
            drop(writer_file);
            res
        })
        .map_err(|e| {
            unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
            fail_iso(e.to_string())
        })?;
    let reader = std::thread::Builder::new()
        .name("extract-read".into())
        .spawn(move || read_bounded_frame(&mut reader_file, MAX_FRAME_RESPONSE_BYTES))
        .map_err(|e| {
            unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
            fail_iso(e.to_string())
        })?;

    let terminate_child = |job: &OwnedHandle, process: &OwnedHandle| {
        // SAFETY: job and process are live handles owned by this function.
        unsafe {
            if TerminateJobObject(job.as_raw_handle(), 1) == 0 {
                TerminateProcess(process.as_raw_handle(), 1);
            }
        }
    };
    let started = Instant::now();
    let mut killed: Option<(ExtractionStatus, String)> = None;
    loop {
        if cancel.load(Ordering::Relaxed) {
            killed = Some((ExtractionStatus::TimedOut, "Extraction cancelled.".into()));
            terminate_child(&job, &process);
            break;
        }
        if started.elapsed() >= deadline {
            killed = Some((
                ExtractionStatus::TimedOut,
                "Document extraction exceeded the 5 s deadline.".into(),
            ));
            terminate_child(&job, &process);
            break;
        }
        // SAFETY: wait briefly for child exit; returns WAIT_OBJECT_0 when done.
        if unsafe { WaitForSingleObject(process.as_raw_handle(), POLL_INTERVAL.as_millis() as u32) }
            == WAIT_OBJECT_0
        {
            break;
        }
    }
    // Drop job immediately (enforcing KILL_ON_JOB_CLOSE) and reap before joining I/O threads.
    drop(job);
    // SAFETY: bounded wait reaps the terminated child before closing pipe readers.
    unsafe { WaitForSingleObject(process.as_raw_handle(), 5_000) };
    drop(process);
    let _ = writer.join();
    let read_res = reader.join();
    if let Some(err) = killed {
        return Err(err);
    }
    match read_res {
        Ok(Ok(frame)) => Ok(frame),
        Ok(Err(_)) => Err((
            ExtractionStatus::Malformed,
            "Worker closed without returning a valid bounded response.".into(),
        )),
        Err(_) => Err((
            ExtractionStatus::Malformed,
            "Worker reader stopped unexpectedly.".into(),
        )),
    }
}

/// Result of passive MS-SHLLINK parsing inside the restricted worker.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LnkTarget {
    Local(String),
    Unverifiable(&'static str),
}

/// Pure safe passive MS-SHLLINK parser (zero COM, network, or icon loading).
/// Extracts a local drive target path from `LinkInfo` only; network/UNC,
/// shell-ID-only, relative-only, or malformed shortcuts yield `Unverifiable`.
pub fn parse_lnk_local_target(data: &[u8]) -> LnkTarget {
    const CLSID_SHELL_LINK: [u8; 16] = [
        0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x46,
    ];
    if data.len() < 76 || data.len() > MAX_LNK_BYTES {
        return LnkTarget::Unverifiable("Shortcut file size is outside supported bounds.");
    }
    if u32::from_le_bytes(data[0..4].try_into().unwrap()) != 0x4C || data[4..20] != CLSID_SHELL_LINK
    {
        return LnkTarget::Unverifiable("Not a valid Windows shortcut header.");
    }
    let flags = u32::from_le_bytes(data[20..24].try_into().unwrap());
    let mut cursor = 76usize;
    if (flags & 0x01) != 0 {
        let Some(len_bytes) = data.get(cursor..cursor + 2) else {
            return LnkTarget::Unverifiable("Truncated shortcut target ID list.");
        };
        let id_len = u16::from_le_bytes([len_bytes[0], len_bytes[1]]) as usize;
        let Some(next) = cursor.checked_add(2).and_then(|v| v.checked_add(id_len)) else {
            return LnkTarget::Unverifiable("Shortcut target ID list overflows.");
        };
        if next > data.len() {
            return LnkTarget::Unverifiable("Truncated shortcut target ID list.");
        }
        cursor = next;
    }
    if (flags & 0x02) == 0 {
        return LnkTarget::Unverifiable("Shortcut has no local LinkInfo target.");
    }
    let Some(info_hdr) = data.get(cursor..cursor + 28) else {
        return LnkTarget::Unverifiable("Truncated shortcut LinkInfo header.");
    };
    let info_size = u32::from_le_bytes(info_hdr[0..4].try_into().unwrap()) as usize;
    let hdr_size = u32::from_le_bytes(info_hdr[4..8].try_into().unwrap()) as usize;
    let info_flags = u32::from_le_bytes(info_hdr[8..12].try_into().unwrap());
    if info_size < 28 || hdr_size < 28 || hdr_size > info_size {
        return LnkTarget::Unverifiable("Invalid shortcut LinkInfo dimensions.");
    }
    let Some(info) = data.get(cursor..cursor.saturating_add(info_size)) else {
        return LnkTarget::Unverifiable("Truncated shortcut LinkInfo block.");
    };
    // Reject network shares / common network relative links passively.
    if (info_flags & 0x01) == 0 || (info_flags & 0x02) != 0 {
        return LnkTarget::Unverifiable("Shortcut points to a network or non-local target.");
    }
    let read_c_ascii = |offset: usize| -> Option<String> {
        let slice = info.get(offset..)?;
        let end = slice.iter().position(|&b| b == 0)?;
        let bytes = &slice[..end];
        if !bytes.is_ascii() {
            return None;
        }
        std::str::from_utf8(bytes).ok().map(str::to_owned)
    };
    let read_c_utf16 = |offset: usize| -> Option<String> {
        let slice = info.get(offset..)?;
        let mut units = Vec::new();
        for pair in slice.chunks_exact(2) {
            let u = u16::from_le_bytes([pair[0], pair[1]]);
            if u == 0 {
                return String::from_utf16(&units).ok();
            }
            units.push(u);
        }
        None
    };
    let (base, suffix) = if hdr_size >= 0x24 && info.len() >= 36 {
        let base_off = u32::from_le_bytes(info[28..32].try_into().unwrap()) as usize;
        let suf_off = u32::from_le_bytes(info[32..36].try_into().unwrap()) as usize;
        let (Some(b), Some(s)) = (read_c_utf16(base_off), read_c_utf16(suf_off)) else {
            return LnkTarget::Unverifiable("Invalid Unicode path in shortcut LinkInfo.");
        };
        (b, s)
    } else {
        let base_off = u32::from_le_bytes(info[16..20].try_into().unwrap()) as usize;
        let suf_off = u32::from_le_bytes(info[24..28].try_into().unwrap()) as usize;
        let (Some(b), Some(s)) = (read_c_ascii(base_off), read_c_ascii(suf_off)) else {
            return LnkTarget::Unverifiable("Non-ASCII or truncated ANSI path in shortcut.");
        };
        (b, s)
    };
    let combined = if suffix.is_empty() {
        base
    } else if base.ends_with('\\') {
        format!("{base}{suffix}")
    } else {
        format!("{base}\\{suffix}")
    };
    let b = combined.as_bytes();
    if combined.is_empty()
        || combined.len() > 32_767
        || !b.first().is_some_and(u8::is_ascii_alphabetic)
        || b.get(1..3) != Some(b":\\")
        || combined.chars().any(|c| {
            c.is_control()
                || c == '"'
                || matches!(
                    c as u32,
                    0x061C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069
                )
        })
    {
        return LnkTarget::Unverifiable("Shortcut target is not a plain local drive path.");
    }
    LnkTarget::Local(combined)
}

fn encode_lnk_response(target: LnkTarget) -> Vec<u8> {
    let mut out = Vec::new();
    match target {
        LnkTarget::Local(path) => {
            out.push(0);
            encode_str(&mut out, &path);
        }
        LnkTarget::Unverifiable(reason) => {
            out.push(1);
            encode_str(&mut out, reason);
        }
    }
    out
}

fn decode_lnk_response(frame: &[u8]) -> Option<Result<String, String>> {
    let (&tag, mut cur) = frame.split_first()?;
    let text = decode_str(&mut cur, 32_767)?;
    if !cur.is_empty() {
        return None;
    }
    match tag {
        0 => Some(Ok(text)),
        1 => Some(Err(text)),
        _ => None,
    }
}

/// Passively extracts EXIF Orientation tag (`0x0112`) from a JPEG APP1 segment.
/// Defaults to `1` (normal) if absent or unreadable.
pub fn read_jpeg_exif_orientation(data: &[u8]) -> u16 {
    if !data.starts_with(&[0xFF, 0xD8]) {
        return 1;
    }
    let mut pos = 2usize;
    while pos + 4 <= data.len() {
        if data[pos] != 0xFF {
            break;
        }
        let marker = data[pos + 1];
        if marker == 0xDA || marker == 0xD9 {
            break;
        }
        let seg_len = u16::from_be_bytes([data[pos + 2], data[pos + 3]]) as usize;
        if seg_len < 2 || pos + 2 + seg_len > data.len() {
            break;
        }
        let seg = &data[pos + 4..pos + 2 + seg_len];
        if marker == 0xE1 && seg.starts_with(b"Exif\0\0") && seg.len() >= 14 {
            let tiff = &seg[6..];
            let le = match &tiff[0..2] {
                b"II" => true,
                b"MM" => false,
                _ => return 1,
            };
            let r16 = |o: usize| -> Option<u16> {
                let s: [u8; 2] = tiff.get(o..o + 2)?.try_into().ok()?;
                Some(if le {
                    u16::from_le_bytes(s)
                } else {
                    u16::from_be_bytes(s)
                })
            };
            let r32 = |o: usize| -> Option<u32> {
                let s: [u8; 4] = tiff.get(o..o + 4)?.try_into().ok()?;
                Some(if le {
                    u32::from_le_bytes(s)
                } else {
                    u32::from_be_bytes(s)
                })
            };
            if r16(2) != Some(42) {
                return 1;
            }
            let Some(ifd_off) = r32(4).map(|v| v as usize) else {
                return 1;
            };
            let Some(count) = r16(ifd_off).map(usize::from) else {
                return 1;
            };
            for i in 0..count.min(128) {
                let entry = ifd_off + 2 + i * 12;
                if r16(entry) == Some(0x0112) {
                    let val = r16(entry + 8).unwrap_or(1);
                    return if (1..=8).contains(&val) { val } else { 1 };
                }
            }
            return 1;
        }
        pos += 2 + seg_len;
    }
    1
}

/// Decodes an untrusted image under strict `image::Limits`, applies passive
/// EXIF orientation, computes a 9x8 horizontal dHash + uniformity flag, and
/// produces a bounded `<= 256x256` RGBA thumbnail.
pub fn fingerprint_image_bytes(data: &[u8]) -> Result<ffinder_gui::ImageFingerprint, &'static str> {
    if data.is_empty() || data.len() > MAX_IMAGE_INPUT_BYTES {
        return Err("Image size is outside supported bounds.");
    }
    let orientation = read_jpeg_exif_orientation(data);
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|_| "Unrecognized image format.")?;
    let Some(format) = reader.format() else {
        return Err("Unrecognized image format.");
    };
    if !matches!(
        format,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::WebP
            | image::ImageFormat::Bmp
            | image::ImageFormat::Gif
    ) {
        return Err("Unsupported image format.");
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIM);
    limits.max_image_height = Some(MAX_IMAGE_DIM);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC_BYTES);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|_| "Could not decode image within safety limits.")?;
    let oriented = match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    };
    let width = oriented.width();
    let height = oriented.height();
    if width == 0 || height == 0 {
        return Err("Image has zero dimensions.");
    }
    // 9x8 grayscale sample -> 64-bit horizontal brightness-difference hash.
    let small = oriented
        .resize_exact(9, 8, image::imageops::FilterType::Triangle)
        .to_luma8();
    let mut min_v = u8::MAX;
    let mut max_v = u8::MIN;
    let mut dhash = 0u64;
    let mut bit = 0u32;
    for y in 0..8 {
        for x in 0..9 {
            let p = small.get_pixel(x, y).0[0];
            min_v = min_v.min(p);
            max_v = max_v.max(p);
        }
        for x in 0..8 {
            if small.get_pixel(x, y).0[0] > small.get_pixel(x + 1, y).0[0] {
                dhash |= 1u64 << bit;
            }
            bit += 1;
        }
    }
    let uniform = max_v.saturating_sub(min_v) < 8;
    let thumb = oriented
        .thumbnail(MAX_THUMB_SIDE, MAX_THUMB_SIDE)
        .to_rgba8();
    let (tw, th) = (thumb.width() as usize, thumb.height() as usize);
    let thumb_rgba = thumb.into_raw();
    if tw > MAX_THUMB_SIDE as usize
        || th > MAX_THUMB_SIDE as usize
        || thumb_rgba.len() != tw * th * 4
    {
        return Err("Thumbnail dimensions exceeded bounds.");
    }
    Ok(ffinder_gui::ImageFingerprint {
        width,
        height,
        dhash,
        uniform,
        thumb_size: [tw, th],
        thumb_rgba,
    })
}

fn encode_image_response(res: Result<ffinder_gui::ImageFingerprint, &'static str>) -> Vec<u8> {
    let mut out = Vec::new();
    match res {
        Ok(fp) => {
            out.push(0);
            out.extend_from_slice(&fp.width.to_le_bytes());
            out.extend_from_slice(&fp.height.to_le_bytes());
            out.extend_from_slice(&fp.dhash.to_le_bytes());
            out.push(u8::from(fp.uniform));
            out.extend_from_slice(&(fp.thumb_size[0] as u32).to_le_bytes());
            out.extend_from_slice(&(fp.thumb_size[1] as u32).to_le_bytes());
            out.extend_from_slice(&(fp.thumb_rgba.len() as u32).to_le_bytes());
            out.extend_from_slice(&fp.thumb_rgba);
        }
        Err(msg) => {
            out.push(1);
            encode_str(&mut out, msg);
        }
    }
    out
}

fn decode_image_response(frame: &[u8]) -> Option<Result<ffinder_gui::ImageFingerprint, String>> {
    let (&tag, mut cur) = frame.split_first()?;
    if tag == 1 {
        let msg = decode_str(&mut cur, 256)?;
        return cur.is_empty().then_some(Err(msg));
    }
    if tag != 0 || cur.len() < 29 {
        return None;
    }
    let read_u32 = |c: &mut &[u8]| -> Option<u32> {
        let (b, rest) = c.split_at_checked(4)?;
        *c = rest;
        Some(u32::from_le_bytes(b.try_into().ok()?))
    };
    let width = read_u32(&mut cur)?;
    let height = read_u32(&mut cur)?;
    let (dh_bytes, rest) = cur.split_at_checked(8)?;
    cur = rest;
    let dhash = u64::from_le_bytes(dh_bytes.try_into().ok()?);
    let (&u_flag, rest) = cur.split_first()?;
    cur = rest;
    if u_flag > 1 {
        return None;
    }
    let tw = read_u32(&mut cur)? as usize;
    let th = read_u32(&mut cur)? as usize;
    let raw_len = read_u32(&mut cur)? as usize;
    if tw > MAX_THUMB_SIDE as usize
        || th > MAX_THUMB_SIDE as usize
        || raw_len != tw.checked_mul(th)?.checked_mul(4)?
        || cur.len() != raw_len
    {
        return None;
    }
    Some(Ok(ffinder_gui::ImageFingerprint {
        width,
        height,
        dhash,
        uniform: u_flag == 1,
        thumb_size: [tw, th],
        thumb_rgba: cur.to_vec(),
    }))
}

/// Pure passive `.lnk` check for D4 quick launcher: rejects shortcuts with
/// command-line arguments (`HasArguments`), elevation (`RunAsUser`),
/// `ForceNoLinkInfo`, environment/Darwin expansion flags, or any
/// non-local/unverifiable `LinkInfo` target. (`HasWorkingDir` / `HasIconLocation`
/// are allowed only because activation spawns the `.exe` directly with zero
/// args and never reads shortcut working directory or icon paths.)
pub fn parse_lnk_for_launch(data: &[u8]) -> Result<String, &'static str> {
    if data.len() < 76 || data.len() > MAX_LNK_BYTES {
        return Err("Shortcut file size is outside supported bounds.");
    }
    let flags = u32::from_le_bytes(data[20..24].try_into().unwrap());
    // HasArguments (0x20) or RunAsUser (0x2000) are forbidden for launcher targets.
    if (flags & 0x20) != 0 {
        return Err("Shortcuts with command-line arguments are excluded.");
    }
    if (flags & 0x2000) != 0 {
        return Err("Elevated shortcuts are excluded.");
    }
    // Reject ForceNoLinkInfo (0x100), HasExpString (0x200), HasDarwinID (0x1000),
    // and PreferEnvironmentPath (0x0200_0000).
    if (flags & (0x100 | 0x200 | 0x1000 | 0x0200_0000)) != 0 {
        return Err("Shortcuts requiring environment or installer expansion are excluded.");
    }
    match parse_lnk_local_target(data) {
        LnkTarget::Local(path) => Ok(path),
        LnkTarget::Unverifiable(reason) => Err(reason),
    }
}

fn encode_bytes_result(res: Result<Vec<u8>, &'static str>) -> Vec<u8> {
    let mut out = Vec::new();
    match res {
        Ok(bytes) => {
            out.push(0);
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(&bytes);
        }
        Err(msg) => {
            out.push(1);
            encode_str(&mut out, msg);
        }
    }
    out
}

fn decode_bytes_result(frame: &[u8]) -> Option<Result<Vec<u8>, String>> {
    let (&tag, mut cur) = frame.split_first()?;
    if tag == 1 {
        let msg = decode_str(&mut cur, 256)?;
        return cur.is_empty().then_some(Err(msg));
    }
    if tag != 0 {
        return None;
    }
    let (len_b, rest) = cur.split_at_checked(4)?;
    let len = u32::from_le_bytes(len_b.try_into().ok()?) as usize;
    if len > MAX_FRAME_RESPONSE_BYTES || rest.len() != len {
        return None;
    }
    Some(Ok(rest.to_vec()))
}

fn decode_bounded_image(data: &[u8]) -> Result<image::DynamicImage, &'static str> {
    if data.is_empty() || data.len() > MAX_IMAGE_INPUT_BYTES {
        return Err("Image size is outside supported bounds.");
    }
    let orientation = read_jpeg_exif_orientation(data);
    let mut reader = image::ImageReader::new(Cursor::new(data))
        .with_guessed_format()
        .map_err(|_| "Unrecognized image format.")?;
    let Some(format) = reader.format() else {
        return Err("Unrecognized image format.");
    };
    if !matches!(
        format,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::WebP
            | image::ImageFormat::Bmp
            | image::ImageFormat::Gif
    ) {
        return Err("Unsupported image format.");
    }
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_IMAGE_DIM);
    limits.max_image_height = Some(MAX_IMAGE_DIM);
    limits.max_alloc = Some(MAX_IMAGE_ALLOC_BYTES);
    reader.limits(limits);
    let img = reader
        .decode()
        .map_err(|_| "Could not decode image within safety limits.")?;
    Ok(match orientation {
        2 => img.fliph(),
        3 => img.rotate180(),
        4 => img.flipv(),
        5 => img.rotate90().fliph(),
        6 => img.rotate90(),
        7 => img.rotate270().fliph(),
        8 => img.rotate270(),
        _ => img,
    })
}

/// Isolated still-image conversion (`0 = JPEG`, `1 = PNG`, `2 = WebP`).
/// Composites alpha onto `matte` RGB when writing JPEG.
pub fn convert_image_bytes(
    data: &[u8],
    target_fmt: u8,
    quality: u8,
    matte: [u8; 3],
) -> Result<Vec<u8>, &'static str> {
    let img = decode_bounded_image(data)?;
    let mut out = Vec::new();
    match target_fmt {
        0 => {
            let rgba = img.to_rgba8();
            let (w, h) = (rgba.width(), rgba.height());
            let mut rgb = image::RgbImage::new(w, h);
            for (x, y, px) in rgba.enumerate_pixels() {
                let a = u16::from(px[3]);
                let inv = 255 - a;
                let blend = |fg: u8, bg: u8| -> u8 {
                    ((u16::from(fg) * a + u16::from(bg) * inv + 127) / 255) as u8
                };
                rgb.put_pixel(
                    x,
                    y,
                    image::Rgb([
                        blend(px[0], matte[0]),
                        blend(px[1], matte[1]),
                        blend(px[2], matte[2]),
                    ]),
                );
            }
            let q = quality.clamp(1, 100);
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q);
            enc.encode_image(&rgb)
                .map_err(|_| "Could not encode JPEG image.")?;
        }
        1 => {
            let mut cur = Cursor::new(&mut out);
            img.write_to(&mut cur, image::ImageFormat::Png)
                .map_err(|_| "Could not encode PNG image.")?;
        }
        2 => {
            let mut cur = Cursor::new(&mut out);
            img.write_to(&mut cur, image::ImageFormat::WebP)
                .map_err(|_| "Could not encode WebP image.")?;
        }
        _ => return Err("Unsupported target image format."),
    }
    if out.len() > MAX_FRAME_RESPONSE_BYTES {
        return Err("Converted image exceeds the 8 MiB worker output cap.");
    }
    Ok(out)
}

/// Bounded pure PDF 1.4 writer embedding 1..=64 images in exact order as JPEG
/// `/DCTDecode` XObjects. Fails completely if any single image fails to decode.
pub fn build_images_pdf_bytes(images: &[&[u8]]) -> Result<Vec<u8>, &'static str> {
    if images.is_empty() || images.len() > MAX_PDF_INPUT_IMAGES {
        return Err("Select 1 to 64 images for PDF creation.");
    }
    let mut encoded_pages = Vec::with_capacity(images.len());
    let mut encoded_total = 0usize;
    for raw in images {
        let img = decode_bounded_image(raw)?;
        let (w, h) = (img.width(), img.height());
        if w == 0 || h == 0 {
            return Err("Image has zero dimensions.");
        }
        let rgba = img.to_rgba8();
        let mut rgb = image::RgbImage::new(w, h);
        for (x, y, px) in rgba.enumerate_pixels() {
            let a = f32::from(px[3]) / 255.0;
            let blend = |c: u8| -> u8 { (f32::from(c) * a + 255.0 * (1.0 - a)).round() as u8 };
            rgb.put_pixel(x, y, image::Rgb([blend(px[0]), blend(px[1]), blend(px[2])]));
        }
        let mut jpeg = Vec::new();
        let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 88);
        enc.encode_image(&rgb)
            .map_err(|_| "Could not encode image page for PDF.")?;
        encoded_total = encoded_total.saturating_add(jpeg.len() + 512);
        if encoded_total > MAX_FRAME_RESPONSE_BYTES {
            return Err("Generated PDF exceeds the 8 MiB worker output cap.");
        }
        encoded_pages.push((w, h, jpeg));
    }
    // Object numbering: 1 = Catalog, 2 = Pages, then per page i: (3+3i Page, 4+3i Content, 5+3i Image).
    let n = encoded_pages.len();
    let mut pdf = Vec::new();
    let mut offsets = vec![0usize; 3 + 3 * n];
    pdf.extend_from_slice(b"%PDF-1.4\n");
    offsets[1] = pdf.len();
    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    offsets[2] = pdf.len();
    let kids: String = (0..n)
        .map(|i| format!("{} 0 R", 3 + 3 * i))
        .collect::<Vec<_>>()
        .join(" ");
    pdf.extend_from_slice(
        format!("2 0 obj\n<< /Type /Pages /Kids [ {kids} ] /Count {n} >>\nendobj\n").as_bytes(),
    );
    for (i, (w, h, jpeg)) in encoded_pages.iter().enumerate() {
        let page_id = 3 + 3 * i;
        let content_id = 4 + 3 * i;
        let img_id = 5 + 3 * i;
        // Scale image proportionally to fit A4 (595 x 842 pt) with 24 pt margins.
        let max_w = 547.0f64;
        let max_h = 794.0f64;
        let scale = (max_w / f64::from(*w)).min(max_h / f64::from(*h));
        let draw_w = f64::from(*w) * scale;
        let draw_h = f64::from(*h) * scale;
        let dx = (595.0 - draw_w) * 0.5;
        let dy = (842.0 - draw_h) * 0.5;
        offsets[page_id] = pdf.len();
        pdf.extend_from_slice(
            format!(
                "{page_id} 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /XObject << /Im0 {img_id} 0 R >> >> /Contents {content_id} 0 R >>\nendobj\n"
            )
            .as_bytes(),
        );
        let content = format!("q {draw_w:.2} 0 0 {draw_h:.2} {dx:.2} {dy:.2} cm /Im0 Do Q\n");
        offsets[content_id] = pdf.len();
        pdf.extend_from_slice(
            format!(
                "{content_id} 0 obj\n<< /Length {} >>\nstream\n{content}endstream\nendobj\n",
                content.len()
            )
            .as_bytes(),
        );
        offsets[img_id] = pdf.len();
        pdf.extend_from_slice(
            format!(
                "{img_id} 0 obj\n<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",
                jpeg.len()
            )
            .as_bytes(),
        );
        pdf.extend_from_slice(jpeg);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
    }
    let xref_pos = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", offsets.len()).as_bytes());
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n",
            offsets.len()
        )
        .as_bytes(),
    );
    if pdf.len() > MAX_FRAME_RESPONSE_BYTES {
        return Err("Generated PDF exceeds the 8 MiB worker output cap.");
    }
    Ok(pdf)
}

/// Removes `stream\n..endstream` payloads so structural PDF token checks do not
/// falsely match compressed image bytes.
fn strip_pdf_streams(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len().min(64 * 1024));
    let mut rest = data;
    while let Some(start) = find_bytes(rest, b"stream\n") {
        out.extend_from_slice(&rest[..start]);
        let after = &rest[start + 7..];
        let Some(end) = find_bytes(after, b"endstream") else {
            break;
        };
        out.push(b'\n');
        rest = &after[end + 9..];
    }
    out.extend_from_slice(rest);
    out
}

/// Independent structural PDF 1.4 verifier run inside the Low-IL worker.
pub fn verify_pdf_bytes(data: &[u8], expected_pages: usize) -> Result<(), &'static str> {
    let trimmed = data.trim_ascii_end();
    if !data.starts_with(b"%PDF-1.4") || !trimmed.ends_with(b"%%EOF") {
        return Err("Invalid PDF header or missing EOF marker.");
    }
    let Some(sx_pos) = find_bytes(trimmed, b"startxref") else {
        return Err("PDF is missing startxref marker.");
    };
    let tail = trimmed[sx_pos + 9..].trim_ascii_start();
    let end_num = tail
        .iter()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(tail.len());
    let xref_offset = std::str::from_utf8(&tail[..end_num])
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
        .ok_or("Invalid PDF startxref offset.")?;
    if xref_offset >= data.len() || !data[xref_offset..].starts_with(b"xref") {
        return Err("PDF startxref does not point to a valid xref table.");
    }
    let structure = strip_pdf_streams(data);
    if find_bytes(&structure, b"/Encrypt").is_some() {
        return Err("Unexpected encrypted PDF output.");
    }
    let count_marker = format!("/Count {expected_pages}");
    let marker_bytes = count_marker.as_bytes();
    let mut found_count = false;
    let mut scan = structure.as_slice();
    while let Some(pos) = find_bytes(scan, marker_bytes) {
        let next = scan.get(pos + marker_bytes.len()).copied();
        if matches!(next, Some(b' ' | b'\n' | b'\r' | b'/' | b'>')) {
            found_count = true;
            break;
        }
        scan = &scan[pos + marker_bytes.len()..];
    }
    if !found_count {
        return Err("PDF page count metadata does not match expected page count.");
    }
    let mut pages_found = 0usize;
    let mut rest = structure.as_slice();
    while let Some(pos) = find_bytes(rest, b"/Type /Page") {
        let after = rest.get(pos + 11).copied().unwrap_or(b' ');
        if after != b's' {
            pages_found += 1;
        }
        rest = &rest[pos + 11..];
    }
    if pages_found != expected_pages {
        return Err("PDF page object count does not match expected page count.");
    }
    Ok(())
}

/// Runs isolated still-image conversion inside the B3 Low-IL worker.
pub fn convert_image_in_worker_with_exe(
    exe: &Path,
    data: &[u8],
    target_fmt: u8,
    quality: u8,
    matte: [u8; 3],
    cancel: &AtomicBool,
) -> Result<Vec<u8>, String> {
    let mut req = Vec::with_capacity(10 + data.len());
    req.push(OPCODE_IMAGE_CONVERT);
    req.push(target_fmt);
    req.push(quality);
    req.extend_from_slice(&matte);
    req.extend_from_slice(&(data.len() as u32).to_le_bytes());
    req.extend_from_slice(data);
    match run_restricted_worker(exe, &req, Duration::from_secs(15), cancel) {
        Ok(reply) => decode_bytes_result(&reply)
            .unwrap_or_else(|| Err("Worker returned an invalid conversion payload.".into())),
        Err((_, msg)) => Err(msg),
    }
}

/// Runs isolated multi-image PDF generation inside the B3 Low-IL worker.
pub fn images_to_pdf_in_worker_with_exe(
    exe: &Path,
    images: &[Vec<u8>],
    cancel: &AtomicBool,
) -> Result<Vec<u8>, String> {
    if images.is_empty() || images.len() > MAX_PDF_INPUT_IMAGES {
        return Err("Select 1 to 64 images for PDF creation.".into());
    }
    let total: usize = images.iter().map(Vec::len).sum();
    if total > MAX_PDF_BATCH_BYTES {
        return Err("Combined image batch exceeds the 24 MiB PDF limit.".into());
    }
    let mut req = Vec::with_capacity(5 + images.len() * 4 + total);
    req.push(OPCODE_IMAGES_TO_PDF);
    req.extend_from_slice(&(images.len() as u32).to_le_bytes());
    for img in images {
        req.extend_from_slice(&(img.len() as u32).to_le_bytes());
        req.extend_from_slice(img);
    }
    match run_restricted_worker(exe, &req, Duration::from_secs(30), cancel) {
        Ok(reply) => decode_bytes_result(&reply)
            .unwrap_or_else(|| Err("Worker returned an invalid PDF payload.".into())),
        Err((_, msg)) => Err(msg),
    }
}

/// Independently verifies generated PDF bytes in a fresh Low-IL worker call.
pub fn verify_pdf_in_worker_with_exe(
    exe: &Path,
    data: &[u8],
    expected_pages: usize,
    cancel: &AtomicBool,
) -> Result<(), String> {
    let mut req = Vec::with_capacity(9 + data.len());
    req.push(OPCODE_PDF_VERIFY);
    req.extend_from_slice(&(expected_pages as u32).to_le_bytes());
    req.extend_from_slice(&(data.len() as u32).to_le_bytes());
    req.extend_from_slice(data);
    match run_restricted_worker(exe, &req, WORKER_DEADLINE, cancel) {
        Ok(reply) => match reply.split_first() {
            Some((0, [])) => Ok(()),
            Some((1, mut cur)) => {
                Err(decode_str(&mut cur, 256).unwrap_or_else(|| "PDF verification failed.".into()))
            }
            _ => Err("Worker returned an invalid PDF verification response.".into()),
        },
        Err((_, msg)) => Err(msg),
    }
}

/// Runs isolated image fingerprinting using an explicit worker executable path.
pub fn fingerprint_image_in_worker_with_exe(
    exe: &Path,
    data: &[u8],
    cancel: &AtomicBool,
) -> Result<ffinder_gui::ImageFingerprint, String> {
    let mut frame = Vec::with_capacity(5 + data.len());
    frame.push(OPCODE_IMAGE_FINGERPRINT);
    frame.extend_from_slice(&(data.len() as u32).to_le_bytes());
    frame.extend_from_slice(data);
    match run_restricted_worker(exe, &frame, WORKER_DEADLINE, cancel) {
        Ok(reply) => decode_image_response(&reply)
            .unwrap_or_else(|| Err("Worker returned an invalid image payload.".into())),
        Err((_, msg)) => Err(msg),
    }
}

/// Runs isolated image fingerprinting inside the B3 Low-IL restricted worker.
pub fn fingerprint_image_in_worker(
    data: &[u8],
    cancel: &AtomicBool,
) -> Result<ffinder_gui::ImageFingerprint, String> {
    let exe = std::env::current_exe().map_err(|_| "Cannot locate worker binary.".to_owned())?;
    fingerprint_image_in_worker_with_exe(&exe, data, cancel)
}

/// Runs passive `.lnk` parsing strictly inside the restricted `extract-worker`.
pub fn parse_lnk_in_worker(
    data: &[u8],
    cancel: &AtomicBool,
) -> Result<Result<String, String>, String> {
    let exe = std::env::current_exe().map_err(|_| "Cannot locate worker binary.".to_owned())?;
    let mut frame = Vec::with_capacity(5 + data.len());
    frame.push(OPCODE_LNK);
    frame.extend_from_slice(&(data.len() as u32).to_le_bytes());
    frame.extend_from_slice(data);
    match run_restricted_worker(&exe, &frame, WORKER_DEADLINE, cancel) {
        Ok(reply) => Ok(decode_lnk_response(&reply)
            .unwrap_or_else(|| Err("Worker returned an invalid shortcut payload.".into()))),
        Err((_, msg)) => Ok(Err(msg)),
    }
}

/// Host entry point: reads verified bytes from an already-checked handle and
/// runs extraction strictly inside the restricted `ffinder.exe extract-worker`
/// child process.
pub fn extract_document_bytes(
    ext: &str,
    data: &[u8],
    cancel: &AtomicBool,
) -> Result<DocumentExtraction, String> {
    let exe = std::env::current_exe().map_err(|e| format!("Cannot locate worker binary: {e}"))?;
    let frame = encode_document_request(ext, data);
    match run_restricted_worker(&exe, &frame, WORKER_DEADLINE, cancel) {
        Ok(reply) => Ok(decode_document_response(&reply).unwrap_or_else(|| {
            result_simple(
                ExtractionStatus::Malformed,
                "",
                "Worker returned an invalid response payload.",
            )
        })),
        Err((status, detail)) => Ok(result_simple(status, "", &detail)),
    }
}

enum PipeOut<'a> {
    Direct(&'a mut io::StdoutLock<'static>),
    Shared(&'a std::cell::RefCell<&'a mut io::StdoutLock<'static>>),
}

impl PipeOut<'_> {
    fn write_frame(&mut self, payload: &[u8]) -> io::Result<()> {
        match self {
            Self::Direct(out) => write_bounded_frame(*out, payload, MAX_FRAME_RESPONSE_BYTES),
            Self::Shared(cell) => {
                let mut out = cell.borrow_mut();
                write_bounded_frame(&mut **out, payload, MAX_FRAME_RESPONSE_BYTES)
            }
        }
    }
}

struct PipeRangeReader<'a> {
    stdin: &'a mut io::StdinLock<'static>,
    stdout: PipeOut<'a>,
    file_len: u64,
    raw_read: u64,
}

impl<'a> PipeRangeReader<'a> {
    fn new(
        stdin: &'a mut io::StdinLock<'static>,
        stdout: &'a mut io::StdoutLock<'static>,
        file_len: u64,
    ) -> Self {
        Self {
            stdin,
            stdout: PipeOut::Direct(stdout),
            file_len,
            raw_read: 0,
        }
    }

    fn new_shared(
        stdin: &'a mut io::StdinLock<'static>,
        stdout: &'a std::cell::RefCell<&'a mut io::StdoutLock<'static>>,
        file_len: u64,
    ) -> Self {
        Self {
            stdin,
            stdout: PipeOut::Shared(stdout),
            file_len,
            raw_read: 0,
        }
    }
}

impl crate::archives::ReadRange for PipeRangeReader<'_> {
    fn len(&self) -> u64 {
        self.file_len
    }

    fn read_at(&mut self, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        if len > crate::archives::MAX_READ_CHUNK {
            return Err("Archive read request exceeded chunk limit.".into());
        }
        let mut req = [0u8; 13];
        req[0] = FRAME_READ_REQ;
        req[1..9].copy_from_slice(&offset.to_le_bytes());
        req[9..13].copy_from_slice(&(len as u32).to_le_bytes());
        self.stdout
            .write_frame(&req)
            .map_err(|_| "Worker pipe closed during archive read.".to_owned())?;
        let reply = read_bounded_frame(self.stdin, crate::archives::MAX_READ_CHUNK + 16)
            .map_err(|_| "Host closed archive read stream.".to_owned())?;
        let (&status, data) = reply
            .split_first()
            .ok_or("Empty archive read reply from host.")?;
        if status != 0 || data.len() != len {
            return Err("Archive range read was rejected by host.".into());
        }
        self.raw_read = self.raw_read.saturating_add(data.len() as u64);
        Ok(data.to_vec())
    }

    fn raw_bytes_read(&self) -> u64 {
        self.raw_read
    }

    fn notify_member_start(&mut self) {
        let _ = self.stdout.write_frame(&[FRAME_PROGRESS, 1]);
    }
}

fn encode_archive_listing_response(res: Result<ArchiveListing, String>) -> Vec<u8> {
    let mut out = Vec::new();
    match res {
        Ok(list) => {
            out.push(0);
            out.push(u8::from(list.read_only));
            out.push(u8::from(list.complete));
            out.extend_from_slice(&(list.entry_count as u32).to_le_bytes());
            out.extend_from_slice(&(list.warnings.len() as u32).to_le_bytes());
            for w in &list.warnings {
                encode_str(&mut out, w);
            }
            out.extend_from_slice(&(list.members.len() as u32).to_le_bytes());
            for m in &list.members {
                out.extend_from_slice(&m.ordinal.to_le_bytes());
                encode_str(&mut out, &m.name);
                out.extend_from_slice(&m.compressed_size.to_le_bytes());
                out.extend_from_slice(&m.uncompressed_size.to_le_bytes());
                out.extend_from_slice(&m.crc32.to_le_bytes());
                out.extend_from_slice(&m.method.to_le_bytes());
                let flags = u8::from(m.is_dir) | (u8::from(m.is_symlink_or_special) << 1);
                out.push(flags);
                match &m.unsupported_reason {
                    Some(r) => {
                        out.push(1);
                        encode_str(&mut out, r);
                    }
                    None => out.push(0),
                }
            }
        }
        Err(msg) => {
            out.push(1);
            encode_str(&mut out, &msg);
        }
    }
    out
}

fn decode_archive_listing_response(frame: &[u8]) -> Option<Result<ArchiveListing, String>> {
    let (&tag, mut cur) = frame.split_first()?;
    if tag == 1 {
        let msg = decode_str(&mut cur, 512)?;
        return cur.is_empty().then_some(Err(msg));
    }
    if tag != 0 || cur.len() < 10 {
        return None;
    }
    let read_u32 = |c: &mut &[u8]| -> Option<u32> {
        let (b, rest) = c.split_at_checked(4)?;
        *c = rest;
        Some(u32::from_le_bytes(b.try_into().ok()?))
    };
    let read_u64 = |c: &mut &[u8]| -> Option<u64> {
        let (b, rest) = c.split_at_checked(8)?;
        *c = rest;
        Some(u64::from_le_bytes(b.try_into().ok()?))
    };
    let read_u16 = |c: &mut &[u8]| -> Option<u16> {
        let (b, rest) = c.split_at_checked(2)?;
        *c = rest;
        Some(u16::from_le_bytes(b.try_into().ok()?))
    };
    let (&ro, rest) = cur.split_first()?;
    let (&comp, rest) = rest.split_first()?;
    cur = rest;
    if ro > 1 || comp > 1 {
        return None;
    }
    let entry_count = read_u32(&mut cur)? as usize;
    let warn_count = read_u32(&mut cur)? as usize;
    if entry_count > MAX_ENTRIES || warn_count > 64 {
        return None;
    }
    let mut warnings = Vec::with_capacity(warn_count);
    for _ in 0..warn_count {
        warnings.push(decode_str(&mut cur, 512)?);
    }
    let member_count = read_u32(&mut cur)? as usize;
    if member_count > MAX_ENTRIES || member_count != entry_count {
        return None;
    }
    let mut members = Vec::with_capacity(member_count);
    for idx in 0..member_count {
        let ordinal = read_u32(&mut cur)?;
        if ordinal != idx as u32 {
            return None;
        }
        let name = decode_str(&mut cur, crate::archives::MAX_MEMBER_NAME_BYTES)?;
        let compressed_size = read_u64(&mut cur)?;
        let uncompressed_size = read_u64(&mut cur)?;
        let crc32 = read_u32(&mut cur)?;
        let method = read_u16(&mut cur)?;
        let (&flags, rest) = cur.split_first()?;
        cur = rest;
        let (&has_reason, rest) = cur.split_first()?;
        cur = rest;
        let unsupported_reason = match has_reason {
            0 => None,
            1 => Some(decode_str(&mut cur, 256)?),
            _ => return None,
        };
        members.push(ArchiveMember {
            ordinal,
            name,
            compressed_size,
            uncompressed_size,
            crc32,
            method,
            is_dir: (flags & 1) != 0,
            is_symlink_or_special: (flags & 2) != 0,
            unsupported_reason,
        });
    }
    if !cur.is_empty() {
        return None;
    }
    Some(Ok(ArchiveListing {
        read_only: ro == 1,
        entry_count,
        members,
        warnings,
        complete: comp == 1,
    }))
}

fn encode_integrity_response(r: &ArchiveIntegrityReport) -> Vec<u8> {
    let mut out = Vec::new();
    let tag = match r.status {
        IntegrityStatus::Verified => 0u8,
        IntegrityStatus::Failed => 1u8,
        IntegrityStatus::Incomplete => 2u8,
    };
    out.push(tag);
    out.extend_from_slice(&(r.verified_count as u32).to_le_bytes());
    out.extend_from_slice(&(r.failed_count as u32).to_le_bytes());
    out.extend_from_slice(&(r.incomplete_count as u32).to_le_bytes());
    out.extend_from_slice(&r.expanded_bytes.to_le_bytes());
    out.extend_from_slice(&r.raw_bytes_read.to_le_bytes());
    encode_str(&mut out, &r.detail);
    out
}

fn decode_integrity_response(frame: &[u8]) -> Option<ArchiveIntegrityReport> {
    let (&tag, mut cur) = frame.split_first()?;
    let status = match tag {
        0 => IntegrityStatus::Verified,
        1 => IntegrityStatus::Failed,
        2 => IntegrityStatus::Incomplete,
        _ => return None,
    };
    let read_u32 = |c: &mut &[u8]| -> Option<u32> {
        let (b, rest) = c.split_at_checked(4)?;
        *c = rest;
        Some(u32::from_le_bytes(b.try_into().ok()?))
    };
    let read_u64 = |c: &mut &[u8]| -> Option<u64> {
        let (b, rest) = c.split_at_checked(8)?;
        *c = rest;
        Some(u64::from_le_bytes(b.try_into().ok()?))
    };
    let verified_count = read_u32(&mut cur)? as usize;
    let failed_count = read_u32(&mut cur)? as usize;
    let incomplete_count = read_u32(&mut cur)? as usize;
    let expanded_bytes = read_u64(&mut cur)?;
    let raw_bytes_read = read_u64(&mut cur)?;
    let detail = decode_str(&mut cur, 512)?;
    if !cur.is_empty() {
        return None;
    }
    Some(ArchiveIntegrityReport {
        status,
        verified_count,
        failed_count,
        incomplete_count,
        expanded_bytes,
        raw_bytes_read,
        detail,
    })
}

/// Runs a streaming read-range session inside the B3 Low-IL restricted worker.
/// Host retains the verified handle and enforces read bounds, raw byte budget,
/// job deadline, per-member deadline, stall watchdog, and cancellation.
#[allow(clippy::too_many_arguments)]
pub fn run_streaming_worker(
    exe: &Path,
    file: &mut std::fs::File,
    file_len: u64,
    initial_frame: &[u8],
    job_deadline: Duration,
    max_progress_resets: usize,
    cancel: &AtomicBool,
    mut on_chunk: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<Vec<u8>, String> {
    use std::io::{Seek, SeekFrom};
    use std::sync::{Arc, Mutex};
    if cancel.load(Ordering::Relaxed) {
        return Err("Archive operation cancelled.".into());
    }
    if file_len >= crate::archives::MAX_RAW_ARCHIVE_BYTES {
        return Err("Archives 4 GiB or larger (ZIP64) are unsupported.".into());
    }
    let (child_in, parent_in) = create_pipe_pair()?;
    let (parent_out, child_out) = create_pipe_pair()?;
    // SAFETY: parent ends must never be inherited by the worker.
    unsafe {
        if SetHandleInformation(parent_in.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) == 0
            || SetHandleInformation(parent_out.as_raw_handle(), HANDLE_FLAG_INHERIT, 0) == 0
        {
            return Err("Could not secure parent worker pipes.".into());
        }
    }
    let nul_sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: null_mut(),
        bInheritHandle: 1,
    };
    let nul_name = wide_null(r"\\.\NUL");
    // SAFETY: NUL device discards child stderr safely.
    let nul_raw = unsafe {
        CreateFileW(
            nul_name.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            &nul_sa,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            null_mut(),
        )
    };
    if nul_raw == INVALID_HANDLE_VALUE || nul_raw.is_null() {
        return Err("Could not open NUL stderr handle.".into());
    }
    // SAFETY: owned once.
    let nul_err = unsafe { OwnedHandle::from_raw_handle(nul_raw) };
    let restricted_token = create_restricted_token()?;
    let job = Arc::new(create_worker_job()?);
    let handles = [
        child_in.as_raw_handle(),
        child_out.as_raw_handle(),
        nul_err.as_raw_handle(),
    ];
    let mut attrs = AttrList::new_handle_list(&handles)?;
    let mut si: STARTUPINFOEXW = unsafe { std::mem::zeroed() };
    si.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
    si.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
    si.StartupInfo.hStdInput = child_in.as_raw_handle();
    si.StartupInfo.hStdOutput = child_out.as_raw_handle();
    si.StartupInfo.hStdError = nul_err.as_raw_handle();
    si.lpAttributeList = attrs.as_ptr();
    let exe_units: Vec<u16> = exe.as_os_str().encode_wide().collect();
    let mut exe_w = exe_units.clone();
    exe_w.push(0);
    let mut cmd_w = Vec::with_capacity(exe_units.len() + WORKER_ARG.len() + 6);
    cmd_w.push(u16::from(b'"'));
    cmd_w.extend_from_slice(&exe_units);
    cmd_w.push(u16::from(b'"'));
    cmd_w.push(u16::from(b' '));
    cmd_w.extend(WORKER_ARG.encode_utf16());
    cmd_w.push(0);
    let (env_w, cwd_w) = minimal_env_block();
    let mut pi: PROCESS_INFORMATION = unsafe { std::mem::zeroed() };
    let flags = CREATE_SUSPENDED
        | CREATE_NO_WINDOW
        | CREATE_UNICODE_ENVIRONMENT
        | EXTENDED_STARTUPINFO_PRESENT;
    // SAFETY: restricted token launch fails closed on error.
    let ok = unsafe {
        CreateProcessAsUserW(
            restricted_token.as_raw_handle(),
            exe_w.as_ptr(),
            cmd_w.as_mut_ptr(),
            null(),
            null(),
            1,
            flags,
            env_w.as_ptr().cast(),
            cwd_w.as_ptr(),
            &si.StartupInfo,
            &mut pi,
        )
    };
    if ok == 0 {
        return Err("Restricted worker could not be started safely.".into());
    }
    // SAFETY: newly returned handles owned once.
    let process = Arc::new(unsafe { OwnedHandle::from_raw_handle(pi.hProcess) });
    let thread = unsafe { OwnedHandle::from_raw_handle(pi.hThread) };
    // SAFETY: process is suspended; assign to job before resuming.
    if unsafe { AssignProcessToJobObject(job.as_raw_handle(), process.as_raw_handle()) } == 0 {
        unsafe { TerminateProcess(process.as_raw_handle(), 1) };
        return Err("Could not assign worker to job object.".into());
    }
    drop(child_in);
    drop(child_out);
    drop(nul_err);
    drop(attrs);
    // SAFETY: process is confined inside job object.
    if unsafe { ResumeThread(thread.as_raw_handle()) } == u32::MAX {
        unsafe { TerminateJobObject(job.as_raw_handle(), 1) };
        return Err("Could not resume worker thread.".into());
    }
    drop(thread);

    let done = Arc::new(AtomicBool::new(false));
    let last_activity = Arc::new(Mutex::new(Instant::now()));
    let member_started = Arc::new(Mutex::new(Instant::now()));
    let killed_reason = Arc::new(Mutex::new(Option::<String>::None));
    let job_started = Instant::now();
    // Watchdog breaks pipe I/O by terminating the worker job on cancel, timeout, or stall.
    let wd_done = done.clone();
    let wd_job = job.clone();
    let wd_proc = process.clone();
    let wd_act = last_activity.clone();
    let wd_mem = member_started.clone();
    let wd_reason = killed_reason.clone();
    // Note: cancel is polled via a scoped thread so no `'static` bound is required.
    let mut result: Result<Vec<u8>, String> = Err("Archive worker exited early.".into());
    std::thread::scope(|scope| {
        let watchdog = scope.spawn(move || {
            loop {
                if wd_done.load(Ordering::Relaxed) {
                    break;
                }
                let reason = if cancel.load(Ordering::Relaxed) {
                    Some("Archive operation cancelled.".to_owned())
                } else if job_started.elapsed() >= job_deadline {
                    Some("Archive operation exceeded its time limit.".to_owned())
                } else if wd_mem.lock().map(|t| t.elapsed()).unwrap_or_default()
                    >= ZIP_MEMBER_DEADLINE
                {
                    Some("Archive member exceeded the 30 s deadline.".to_owned())
                } else if wd_act.lock().map(|t| t.elapsed()).unwrap_or_default()
                    >= ZIP_STALL_TIMEOUT
                {
                    Some("Archive worker stalled without progress for 5 s.".to_owned())
                } else {
                    None
                };
                if let Some(msg) = reason {
                    if let Ok(mut slot) = wd_reason.lock() {
                        *slot = Some(msg);
                    }
                    // SAFETY: Arc keeps both handles alive until after watchdog joins.
                    unsafe {
                        if TerminateJobObject(wd_job.as_raw_handle(), 1) == 0 {
                            TerminateProcess(wd_proc.as_raw_handle(), 1);
                        }
                    }
                    break;
                }
                std::thread::sleep(POLL_INTERVAL);
            }
        });

        let mut writer = std::fs::File::from(parent_in);
        let mut reader = std::fs::File::from(parent_out);
        let mut raw_budget_used = 0u64;
        let mut progress_resets_used = 0usize;
        let run_res: Result<Vec<u8>, String> = (|| {
            write_bounded_frame(&mut writer, initial_frame, MAX_FRAME_REQUEST_BYTES)
                .map_err(|_| "Could not send request to archive worker.".to_owned())?;
            loop {
                let frame = read_bounded_frame(&mut reader, MAX_FRAME_RESPONSE_BYTES)
                    .map_err(|_| "Archive worker closed without completing.".to_owned())?;
                let (&kind, payload) = frame
                    .split_first()
                    .ok_or("Empty frame received from archive worker.")?;
                match kind {
                    FRAME_READ_REQ => {
                        if payload.len() != 12 {
                            return Err("Malformed archive read request from worker.".into());
                        }
                        let offset = u64::from_le_bytes(payload[0..8].try_into().unwrap());
                        let len = u32::from_le_bytes(payload[8..12].try_into().unwrap()) as usize;
                        if len == 0 || len > crate::archives::MAX_READ_CHUNK {
                            return Err("Archive worker read chunk outside allowed bounds.".into());
                        }
                        let end = offset
                            .checked_add(len as u64)
                            .ok_or("Archive read offset overflow.")?;
                        if end > file_len {
                            return Err("Archive read exceeded verified file size.".into());
                        }
                        raw_budget_used = raw_budget_used.saturating_add(len as u64);
                        if raw_budget_used > crate::archives::MAX_JOB_RAW_BYTES {
                            return Err("Raw archive read budget (8 GiB) exceeded.".into());
                        }
                        if let Ok(mut t) = last_activity.lock() {
                            *t = Instant::now();
                        }
                        let mut reply = vec![0u8; 1 + len];
                        reply[0] = 0;
                        file.seek(SeekFrom::Start(offset))
                            .and_then(|_| file.read_exact(&mut reply[1..]))
                            .map_err(|_| "Could not read verified archive bytes.".to_owned())?;
                        write_bounded_frame(
                            &mut writer,
                            &reply,
                            crate::archives::MAX_READ_CHUNK + 16,
                        )
                        .map_err(|_| "Archive worker stopped accepting read data.".to_owned())?;
                    }
                    FRAME_PROGRESS => {
                        if payload != [1] || progress_resets_used >= max_progress_resets {
                            return Err("Unexpected progress frame from archive worker.".into());
                        }
                        progress_resets_used += 1;
                        let now = Instant::now();
                        if let Ok(mut t) = member_started.lock() {
                            *t = now;
                        }
                        if let Ok(mut t) = last_activity.lock() {
                            *t = now;
                        }
                    }
                    FRAME_DATA_CHUNK => {
                        if payload.is_empty() {
                            return Err("Empty data chunk received from archive worker.".into());
                        }
                        if let Ok(mut t) = last_activity.lock() {
                            *t = Instant::now();
                        }
                        on_chunk(payload)?;
                    }
                    FRAME_RESULT => return Ok(payload.to_vec()),
                    _ => return Err("Unexpected frame type from archive worker.".into()),
                }
            }
        })();
        drop(writer);
        drop(reader);
        done.store(true, Ordering::Relaxed);
        let _ = watchdog.join();
        result = if let Ok(guard) = killed_reason.lock()
            && let Some(msg) = guard.as_ref()
        {
            Err(msg.clone())
        } else {
            run_res
        };
    });
    // Enforce KILL_ON_JOB_CLOSE and reap before releasing process handle.
    // SAFETY: watchdog joined above, so Arc strong count is 1.
    unsafe {
        if TerminateJobObject(job.as_raw_handle(), 1) == 0 {
            TerminateProcess(process.as_raw_handle(), 1);
        }
    }
    drop(job);
    // SAFETY: bounded wait reaps the worker cleanly.
    unsafe { WaitForSingleObject(process.as_raw_handle(), 5_000) };
    drop(process);
    result
}

/// Inspects a verified archive handle in the B3 Low-IL streaming worker.
pub fn inspect_archive_file(
    file: &mut std::fs::File,
    file_len: u64,
    read_only: bool,
    cancel: &AtomicBool,
) -> Result<ArchiveListing, String> {
    let exe = std::env::current_exe().map_err(|_| "Cannot locate worker binary.".to_owned())?;
    inspect_archive_file_with_exe(&exe, file, file_len, read_only, cancel)
}

/// Inspects a verified archive handle using an explicit worker executable path.
pub fn inspect_archive_file_with_exe(
    exe: &Path,
    file: &mut std::fs::File,
    file_len: u64,
    read_only: bool,
    cancel: &AtomicBool,
) -> Result<ArchiveListing, String> {
    let mut req = Vec::with_capacity(10);
    req.push(OPCODE_ZIP_INSPECT);
    req.extend_from_slice(&file_len.to_le_bytes());
    req.push(u8::from(read_only));
    let payload = run_streaming_worker(
        exe,
        file,
        file_len,
        &req,
        ZIP_CD_DEADLINE,
        0,
        cancel,
        |_| Err("Unexpected data frame during archive inspection.".into()),
    )?;
    decode_archive_listing_response(&payload)
        .unwrap_or_else(|| Err("Worker returned an invalid archive listing payload.".into()))
}

/// Verifies selected (or all) archive members inside the B3 Low-IL streaming
/// worker without writing any files.
pub fn verify_archive_file(
    file: &mut std::fs::File,
    file_len: u64,
    read_only: bool,
    ordinals: &[u32],
    expanded_budget: u64,
    cancel: &AtomicBool,
) -> Result<ArchiveIntegrityReport, String> {
    let exe = std::env::current_exe().map_err(|_| "Cannot locate worker binary.".to_owned())?;
    verify_archive_file_with_exe(
        &exe,
        file,
        file_len,
        read_only,
        ordinals,
        expanded_budget,
        cancel,
    )
}

/// Verifies archive members using an explicit worker executable path.
pub fn verify_archive_file_with_exe(
    exe: &Path,
    file: &mut std::fs::File,
    file_len: u64,
    read_only: bool,
    ordinals: &[u32],
    expanded_budget: u64,
    cancel: &AtomicBool,
) -> Result<ArchiveIntegrityReport, String> {
    if ordinals.len() > MAX_ENTRIES {
        return Err("Too many archive member ordinals requested.".into());
    }
    let mut req = Vec::with_capacity(22 + ordinals.len() * 4);
    req.push(OPCODE_ZIP_VERIFY);
    req.extend_from_slice(&file_len.to_le_bytes());
    req.push(u8::from(read_only));
    req.extend_from_slice(&expanded_budget.to_le_bytes());
    req.extend_from_slice(&(ordinals.len() as u32).to_le_bytes());
    for &o in ordinals {
        req.extend_from_slice(&o.to_le_bytes());
    }
    let max_progress = if ordinals.is_empty() {
        MAX_ENTRIES
    } else {
        ordinals.len()
    };
    let payload = run_streaming_worker(
        exe,
        file,
        file_len,
        &req,
        ZIP_JOB_DEADLINE,
        max_progress,
        cancel,
        |_| Err("Unexpected data frame during archive integrity test.".into()),
    )?;
    decode_integrity_response(&payload)
        .ok_or_else(|| "Worker returned an invalid integrity report payload.".to_owned())
}

/// Streams a single archive member's decoded bytes out of the B3 Low-IL worker,
/// returning `(expected_size, expected_crc, actual_size, actual_crc)`.
pub fn extract_archive_member_with_exe(
    exe: &Path,
    file: &mut std::fs::File,
    file_len: u64,
    ordinal: u32,
    max_member_bytes: u64,
    cancel: &AtomicBool,
    mut on_chunk: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<(u64, u32, u64, u32), String> {
    let mut req = Vec::with_capacity(21);
    req.push(OPCODE_ZIP_EXTRACT_MEMBER);
    req.extend_from_slice(&file_len.to_le_bytes());
    req.extend_from_slice(&ordinal.to_le_bytes());
    req.extend_from_slice(&max_member_bytes.to_le_bytes());
    let mut host_bytes = 0u64;
    let mut host_crc = crc32fast::Hasher::new();
    let payload = run_streaming_worker(
        exe,
        file,
        file_len,
        &req,
        ZIP_JOB_DEADLINE,
        1,
        cancel,
        |chunk| {
            host_bytes = host_bytes
                .checked_add(chunk.len() as u64)
                .ok_or("Extracted member size overflow.")?;
            if host_bytes > max_member_bytes {
                return Err("Extracted member exceeded expanded byte budget.".into());
            }
            host_crc.update(chunk);
            on_chunk(chunk)
        },
    )?;
    let (&tag, mut cur) = payload
        .split_first()
        .ok_or("Empty extraction response from worker.")?;
    if tag == 1 {
        let msg = decode_str(&mut cur, 512).unwrap_or_else(|| "Member extraction failed.".into());
        return Err(msg);
    }
    if tag != 0 || cur.len() != 24 {
        return Err("Invalid extraction result frame from worker.".into());
    }
    let exp_sz = u64::from_le_bytes(cur[0..8].try_into().unwrap());
    let exp_crc = u32::from_le_bytes(cur[8..12].try_into().unwrap());
    let act_sz = u64::from_le_bytes(cur[12..20].try_into().unwrap());
    let act_crc = u32::from_le_bytes(cur[20..24].try_into().unwrap());
    let final_host_crc = host_crc.finalize();
    if host_bytes != exp_sz
        || host_bytes != act_sz
        || final_host_crc != exp_crc
        || final_host_crc != act_crc
    {
        return Err("Extracted member bytes did not match header size or CRC32.".into());
    }
    Ok((exp_sz, exp_crc, host_bytes, final_host_crc))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut zip = zip::ZipWriter::new(&mut cursor);
            let opts = zip::write::SimpleFileOptions::default();
            for (name, body) in entries {
                zip.start_file(*name, opts).unwrap();
                zip.write_all(body).unwrap();
            }
            zip.finish().unwrap();
        }
        cursor.into_inner()
    }

    #[test]
    fn document_failure_does_not_stop_the_next_input() {
        // Malformed PDF.
        assert_eq!(
            extract_bytes("pdf", b"not a pdf").status,
            ExtractionStatus::Malformed
        );
        // Encrypted PDF.
        assert_eq!(
            extract_bytes("pdf", b"%PDF-1.4\n<< /Encrypt 1 0 R >>\n%%EOF").status,
            ExtractionStatus::Encrypted
        );
        // Image-only PDF yields Empty, never Ok.
        assert_eq!(
            extract_bytes(
                "pdf",
                b"%PDF-1.4\n<< /Subtype /Image >>\nstream\nraw\nendstream\n%%EOF"
            )
            .status,
            ExtractionStatus::Empty
        );
        // Good PDF strips synthetic heading so literal search cannot match "PDF text excerpt".
        let good_pdf =
            b"%PDF-1.4\n<< /Length 20 >>\nstream\nBT (hello world) Tj ET\nendstream\n%%EOF";
        let ok_pdf = extract_bytes("pdf", good_pdf);
        assert_eq!(ok_pdf.status, ExtractionStatus::Ok);
        assert_eq!(ok_pdf.part_label, "PDF text excerpt");
        assert!(!ok_pdf.complete);
        assert!(ok_pdf.text.contains("hello world"));
        assert!(!ok_pdf.text.contains("PDF text excerpt"));

        // Encrypted Office OLE2 header.
        assert_eq!(
            extract_bytes("docx", OLE2_MAGIC).status,
            ExtractionStatus::Encrypted
        );
        // XML with DOCTYPE rejected.
        let doctype_docx = make_zip(&[(
            "word/document.xml",
            br#"<!DOCTYPE foo><w:document><w:t>secret</w:t></w:document>"#,
        )]);
        assert_eq!(
            extract_bytes("docx", &doctype_docx).status,
            ExtractionStatus::Malformed
        );
        // Oversized expanded XML member rejected.
        let huge = format!("<w:t>{}</w:t>", "a".repeat(MAX_EXPANDED_BYTES + 10));
        let bomb_docx = make_zip(&[("word/document.xml", huge.as_bytes())]);
        assert_eq!(
            extract_bytes("docx", &bomb_docx).status,
            ExtractionStatus::TooLarge
        );
        // PPTX strips "First slide" heading and flags incomplete when slide2 exists.
        let pptx = make_zip(&[
            (
                "ppt/slides/slide1.xml",
                br#"<p:sld><a:t>Alpha slide text</a:t></p:sld>"#,
            ),
            (
                "ppt/slides/slide2.xml",
                br#"<p:sld><a:t>Hidden slide two</a:t></p:sld>"#,
            ),
        ]);
        let ok_pptx = extract_bytes("pptx", &pptx);
        assert_eq!(ok_pptx.status, ExtractionStatus::Ok);
        assert!(!ok_pptx.complete);
        assert_eq!(ok_pptx.part_label, "First slide");
        assert!(ok_pptx.text.contains("Alpha slide text"));
        assert!(!ok_pptx.text.contains("First slide"));
        // Oversized response frame rejected before allocation.
        let mut bad_frame = Vec::new();
        bad_frame.extend_from_slice(&(MAX_FRAME_RESPONSE_BYTES as u32 + 1).to_le_bytes());
        assert!(read_bounded_frame(&mut Cursor::new(bad_frame), MAX_FRAME_RESPONSE_BYTES).is_err());
        // Follow-up valid DOCX still succeeds cleanly.
        let good_docx = make_zip(&[(
            "word/document.xml",
            br#"<w:document><w:p><w:t>next file works</w:t></w:p></w:document>"#,
        )]);
        let ok_docx = extract_bytes("docx", &good_docx);
        assert_eq!(ok_docx.status, ExtractionStatus::Ok);
        assert!(ok_docx.complete);
        assert!(ok_docx.text.contains("next file works"));

        // Oversized ZIP entry count (> 4,096) rejected before ZipArchive allocation.
        let mut fake_eocd = vec![0u8; 22];
        fake_eocd[0..4].copy_from_slice(b"PK\x05\x06");
        fake_eocd[8..10].copy_from_slice(&4097u16.to_le_bytes());
        fake_eocd[10..12].copy_from_slice(&4097u16.to_le_bytes());
        assert_eq!(
            extract_bytes("docx", &fake_eocd).status,
            ExtractionStatus::TooLarge
        );

        // Excerpt > 64 KiB sets excerpt_truncated = true and complete = false.
        let long_xml = format!("<w:t>{}</w:t>", "b".repeat(MAX_EXCERPT_BYTES + 100));
        let long_docx = make_zip(&[("word/document.xml", long_xml.as_bytes())]);
        let trunc = extract_bytes("docx", &long_docx);
        assert_eq!(trunc.status, ExtractionStatus::Ok);
        assert!(trunc.excerpt_truncated);
        assert!(!trunc.complete);
        assert!(trunc.text.len() <= MAX_EXCERPT_BYTES);

        // Nested ODF paragraph retains trailing outer text, and CData is decoded.
        let nested_odf = make_zip(&[(
            "content.xml",
            br#"<office:text><text:p>outer <text:p>inner</text:p> tail<![CDATA[ cdata]]></text:p></office:text>"#,
        )]);
        let ok_odf = extract_bytes("odt", &nested_odf);
        assert_eq!(ok_odf.status, ExtractionStatus::Ok);
        assert!(ok_odf.text.contains("outer"));
        assert!(ok_odf.text.contains("tail"));
        assert!(ok_odf.text.contains("cdata"));
    }

    #[test]
    fn image_fingerprint_fixture_pack_checks_scale_uniform_and_corrupt() {
        let make_png = |img: &image::RgbImage| -> Vec<u8> {
            let mut out = Cursor::new(Vec::new());
            img.write_to(&mut out, image::ImageFormat::Png).unwrap();
            out.into_inner()
        };
        // High-contrast gradient pattern (200x100) and scaled copy (100x50).
        let base = image::RgbImage::from_fn(200, 100, |x, y| {
            let r = ((x * 255) / 200) as u8;
            let g = ((y * 255) / 100) as u8;
            let b = (((x ^ y) * 3) % 256) as u8;
            image::Rgb([r, g, b])
        });
        let scaled = image::imageops::resize(&base, 100, 50, image::imageops::FilterType::Triangle);
        let fp_base = fingerprint_image_bytes(&make_png(&base)).unwrap();
        let fp_scaled = fingerprint_image_bytes(&make_png(&scaled)).unwrap();
        assert!(!fp_base.uniform);
        assert_eq!((fp_base.width, fp_base.height), (200, 100));
        assert!(fp_base.thumb_size[0] <= 256 && fp_base.thumb_size[1] <= 256);
        assert!((fp_base.dhash ^ fp_scaled.dhash).count_ones() <= 4);

        // Flat solid image is marked uniform.
        let flat = image::RgbImage::from_pixel(64, 64, image::Rgb([120, 120, 120]));
        assert!(fingerprint_image_bytes(&make_png(&flat)).unwrap().uniform);

        // Opposite gradient produces high Hamming distance.
        let opposite = image::RgbImage::from_fn(200, 100, |x, y| {
            let r = (255 - (x * 255) / 200) as u8;
            let g = (255 - (y * 255) / 100) as u8;
            image::Rgb([r, g, 0])
        });
        let fp_opp = fingerprint_image_bytes(&make_png(&opposite)).unwrap();
        assert!((fp_base.dhash ^ fp_opp.dhash).count_ones() > 12);

        // Recompressed JPEG copy matches the PNG within a tight Hamming distance.
        let mut jpeg_copy = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(base.clone())
            .write_to(&mut jpeg_copy, image::ImageFormat::Jpeg)
            .unwrap();
        let fp_jpeg = fingerprint_image_bytes(&jpeg_copy.into_inner()).unwrap();
        assert!((fp_base.dhash ^ fp_jpeg.dhash).count_ones() <= 4);

        // Resized screenshot / low-detail panel stays marked uniform or distinct.
        let screenshot = image::RgbImage::from_fn(320, 200, |x, y| {
            if (20..300).contains(&x) && (20..40).contains(&y) {
                image::Rgb([40, 40, 40])
            } else {
                image::Rgb([245, 245, 245])
            }
        });
        let shot_small =
            image::imageops::resize(&screenshot, 160, 100, image::imageops::FilterType::Triangle);
        let fp_shot = fingerprint_image_bytes(&make_png(&screenshot)).unwrap();
        let fp_shot_small = fingerprint_image_bytes(&make_png(&shot_small)).unwrap();
        assert!((fp_shot.dhash ^ fp_shot_small.dhash).count_ones() <= 4);

        // Corrupt bytes fail closed.
        assert!(fingerprint_image_bytes(b"not an image").is_err());

        // EXIF Orientation=6 tag inside a real JPEG rotates dimensions back to upright.
        let rotated_pixels = image::DynamicImage::ImageRgb8(base.clone()).rotate270();
        let mut rot_jpeg = Cursor::new(Vec::new());
        rotated_pixels
            .write_to(&mut rot_jpeg, image::ImageFormat::Jpeg)
            .unwrap();
        let raw_rot = rot_jpeg.into_inner();
        let mut app1 = vec![0xFF, 0xE1, 0x00, 0x22];
        app1.extend_from_slice(b"Exif\0\0");
        app1.extend_from_slice(b"II");
        app1.extend_from_slice(&42u16.to_le_bytes());
        app1.extend_from_slice(&8u32.to_le_bytes());
        app1.extend_from_slice(&1u16.to_le_bytes());
        app1.extend_from_slice(&0x0112u16.to_le_bytes());
        app1.extend_from_slice(&3u16.to_le_bytes());
        app1.extend_from_slice(&1u32.to_le_bytes());
        app1.extend_from_slice(&6u16.to_le_bytes());
        app1.extend_from_slice(&0u16.to_le_bytes());
        app1.extend_from_slice(&0u32.to_le_bytes());
        let mut exif_rot_jpeg = Vec::with_capacity(raw_rot.len() + app1.len());
        exif_rot_jpeg.extend_from_slice(&raw_rot[..2]);
        exif_rot_jpeg.extend_from_slice(&app1);
        exif_rot_jpeg.extend_from_slice(&raw_rot[2..]);
        assert_eq!(read_jpeg_exif_orientation(&exif_rot_jpeg), 6);
        let fp_rot = fingerprint_image_bytes(&exif_rot_jpeg).unwrap();
        assert_eq!((fp_rot.width, fp_rot.height), (200, 100));
        assert!((fp_base.dhash ^ fp_rot.dhash).count_ones() <= 4);
    }
}
