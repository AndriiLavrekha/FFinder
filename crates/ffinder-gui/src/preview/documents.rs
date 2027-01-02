//! Passive text snippets and ZIP listings. Do not follow document
//! relationships, run scripts or write archive members to disk.
use super::{Loaded, MAX_TEXT_BYTES, without_cut_letter};
use quick_xml::{Reader, events::Event};
use std::io::{self, Cursor, Read};
use zip::ZipArchive;

mod pdf;

const MAX_FILE: u64 = 8 * 1024 * 1024;
const MAX_EXPANDED: usize = 1024 * 1024;
const MAX_ENTRIES: usize = 4096;
const MAX_LISTED: usize = 200;

pub(super) fn supports(ext: &str) -> bool {
    matches!(
        ext,
        "pdf" | "zip" | "jar" | "docx" | "pptx" | "xlsx" | "odt" | "ods" | "odp"
    )
}

fn shortened(mut text: String) -> String {
    if text.len() > MAX_TEXT_BYTES as usize {
        let n = without_cut_letter(&text.as_bytes()[..MAX_TEXT_BYTES as usize - 4]).len();
        text.truncate(n);
        text.push_str("\n…");
    }
    text
}

pub(super) fn source(text: &str) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    for (i, line) in text.lines().enumerate() {
        let _ = writeln!(out, "{:>4}   {}", i + 1, line.replace('\t', "    "));
        if out.len() > MAX_TEXT_BYTES as usize {
            break;
        }
    }
    shortened(out)
}

pub(super) fn read(file: std::fs::File, ext: &str) -> io::Result<Loaded> {
    let too_large =
        || Loaded::Nothing("Preview is limited to documents and archives up to 8 MiB.".into());
    if file.metadata()?.len() > MAX_FILE {
        return Ok(too_large());
    }
    let mut data = Vec::new();
    file.take(MAX_FILE + 1).read_to_end(&mut data)?;
    if data.len() as u64 > MAX_FILE {
        return Ok(too_large());
    }
    let result = if ext == "pdf" {
        pdf::snippet(&data)
    } else {
        archive(&data, ext)
    };
    Ok(match result {
        Some(text) if !text.trim().is_empty() => Loaded::Text(shortened(text)),
        _ => Loaded::Nothing(
            "No readable preview. This file may be encrypted, damaged, image-only or too complex."
                .into(),
        ),
    })
}

fn archive(data: &[u8], ext: &str) -> Option<String> {
    // Limit the directory before letting the ZIP reader allocate its index.
    // Standard single-disk ZIP only, with no trailing data or ZIP64 structures.
    let start = data.len().saturating_sub(65535 + 22);
    let at = start + data[start..].windows(4).rposition(|v| v == b"PK\x05\x06")?;
    let end = data.get(at..at + 22)?;
    let short = |n: usize| usize::from(u16::from_le_bytes([end[n], end[n + 1]]));
    let count = short(10);
    if count > MAX_ENTRIES
        || short(4) != 0
        || short(6) != 0
        || short(8) != count
        || at + 22 + short(20) != data.len()
        || data
            .get(at.saturating_sub(20)..)
            .is_some_and(|p| p.starts_with(b"PK\x06\x07"))
    {
        return None;
    }
    let mut archive = ZipArchive::new(Cursor::new(data)).ok()?;
    if archive.len() != count {
        return None;
    }
    if matches!(ext, "zip" | "jar") {
        let mut out = format!("{count} archive entries\n\n");
        for name in archive.file_names().take(MAX_LISTED) {
            let name = name.ok()?;
            if name.len() > 1024 {
                return None;
            }
            out.extend(
                name.chars()
                    .map(|ch| if ch.is_control() { '�' } else { ch }),
            );
            out.push('\n');
        }
        if count > MAX_LISTED {
            out.push_str("… More entries not shown");
        }
        return Some(out);
    }
    let entry = match ext {
        "docx" => "word/document.xml",
        "xlsx" => "xl/sharedStrings.xml",
        "pptx" => "ppt/slides/slide1.xml",
        _ => "content.xml",
    };
    let member = archive.by_name(entry).ok()?;
    let size = member.size();
    if size > MAX_EXPANDED as u64 {
        return None;
    }
    let mut xml = String::new();
    member
        .take(MAX_EXPANDED as u64 + 1)
        .read_to_string(&mut xml)
        .ok()?;
    if xml.len() as u64 != size {
        return None;
    }
    let text = xml_text(&xml, entry == "content.xml")?;
    match ext {
        "xlsx" => Some(format!("Workbook text values\n\n{text}")),
        "pptx" => Some(format!("First slide\n\n{text}")),
        _ => Some(text),
    }
}

fn xml_text(xml: &str, open_document: bool) -> Option<String> {
    let mut reader = Reader::from_str(xml);
    let mut result = String::new();
    let mut depth = 0usize;
    let mut active = None;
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
                    active = Some(depth);
                }
            }
            Event::End(end) => {
                if active == Some(depth) {
                    active = None;
                }
                depth = depth.checked_sub(1)?;
                if matches!(end.local_name().as_ref(), b"p" | b"h" | b"si") {
                    result.push('\n');
                }
            }
            Event::Text(text) if active.is_some() => result.push_str(&text.decode().ok()?),
            Event::GeneralRef(entity) if active.is_some() => {
                let name = entity.decode().ok()?;
                let escaped = format!("&{name};");
                result.push_str(&quick_xml::escape::unescape(&escaped).ok()?);
            }
            Event::Empty(tag) if tag.local_name().as_ref() == b"br" => result.push('\n'),
            Event::Empty(tag) if tag.local_name().as_ref() == b"tab" => result.push('\t'),
            Event::Eof => return (depth == 0 && !result.trim().is_empty()).then_some(result),
            _ => {}
        }
    }
}
