//! Plain literal text shown by Tj / TJ in unfiltered or FlateDecode streams.
//! This is an excerpt, not a PDF renderer. Never resolve references or actions.
use super::MAX_EXPANDED;
use std::io::Read;

fn find(data: &[u8], needle: &[u8]) -> Option<usize> {
    data.windows(needle.len())
        .position(|window| window == needle)
}

pub(super) fn snippet(data: &[u8]) -> Option<String> {
    if !data.starts_with(b"%PDF-")
        || !data.trim_ascii_end().ends_with(b"%%EOF")
        || find(data, b"/Encrypt").is_some()
    {
        return None;
    }
    let mut rest = data;
    let mut budget = MAX_EXPANDED;
    let mut text = String::new();
    for _ in 0..128 {
        let Some(at) = find(rest, b"stream") else {
            break;
        };
        let dictionary = rest[..at].trim_ascii_end();
        let body = &rest[at + 6..];
        let body = body
            .strip_prefix(b"\r\n")
            .or_else(|| body.strip_prefix(b"\n"))?;
        let end = find(body, b"endstream")?;
        rest = &body[end + 9..];
        if !dictionary.ends_with(b">>") || find(dictionary, b"/Image").is_some() {
            continue;
        }
        let stream = &body[..end];
        let mut inflated = Vec::new();
        let decoded = if find(dictionary, b"/Filter").is_none() {
            stream
        } else if find(dictionary, b"/FlateDecode").is_some() {
            flate2::read::ZlibDecoder::new(stream)
                .take(budget as u64 + 1)
                .read_to_end(&mut inflated)
                .ok()?;
            &inflated
        } else {
            continue;
        };
        budget = budget.checked_sub(decoded.len())?;
        if let Ok(operators) = std::str::from_utf8(decoded) {
            extract(operators, &mut text)?;
        }
        if !text.trim().is_empty() {
            return Some(format!("PDF text excerpt\n\n{text}"));
        }
    }
    None
}

fn extract(operators: &str, text: &mut String) -> Option<()> {
    let mut rest = operators;
    while let Some((_, block)) = rest.split_once("BT") {
        let (body, next) = block.split_once("ET")?;
        rest = next;
        let mut chars = body.chars();
        let mut pending = String::new();
        while let Some(ch) = chars.next() {
            match ch {
                '(' => {
                    let mut depth = 1usize;
                    while depth > 0 {
                        let glyph = match chars.next()? {
                            '\\' => match chars.next()? {
                                'n' | 'r' => '\n',
                                't' => '\t',
                                other => other,
                            },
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
                }
                _ => {}
            }
        }
    }
    Some(())
}
