//! Preview builds the actual destination passed to the host.
use crate::{FileStamp, validate_file_name};
use chrono::{DateTime, Datelike, Local};
use regex::{Regex, RegexBuilder};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Case {
    Keep,
    Lower,
    Upper,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Date {
    None,
    Created,
    Modified,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Rules {
    pub extension: bool,
    pub find: String,
    pub regex: bool,
    pub replace: String,
    pub case: Case,
    pub trim: bool,
    pub remove: String,
    pub prefix: String,
    pub suffix: String,
    pub number: bool,
    pub start: u64,
    pub width: usize,
    pub date: Date,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            extension: false,
            find: String::new(),
            regex: false,
            replace: String::new(),
            case: Case::Keep,
            trim: false,
            remove: String::new(),
            prefix: String::new(),
            suffix: String::new(),
            number: false,
            start: 1,
            width: 3,
            date: Date::None,
        }
    }
}

enum Part<'a> {
    Text(&'a str),
    Group(usize),
}

pub(super) struct Compiled<'a> {
    rules: &'a Rules,
    pattern: Option<Regex>,
    parts: Vec<Part<'a>>,
}

impl Rules {
    pub fn compile(&self) -> Result<Compiled<'_>, String> {
        if self.number && !(1..=20).contains(&self.width) {
            return Err("Use 1 to 20 digits.".into());
        }
        if self.find.len() > 128 {
            return Err("Shorten Find to 128 UTF-8 bytes or less.".into());
        }
        if [&self.replace, &self.prefix, &self.suffix, &self.remove]
            .into_iter()
            .any(|text| text.encode_utf16().count() > 255)
        {
            return Err("Each field can contain up to 255 UTF-16 units.".into());
        }
        if self.find.is_empty() {
            if self.regex || !self.replace.is_empty() {
                return Err("Enter a Find pattern.".into());
            }
            return Ok(Compiled {
                rules: self,
                pattern: None,
                parts: Vec::new(),
            });
        }
        let expression = if self.regex {
            self.find.clone()
        } else {
            regex::escape(&self.find)
        };
        let re = RegexBuilder::new(&expression)
            .size_limit(1024 * 1024)
            .dfa_size_limit(1024 * 1024)
            .nest_limit(32)
            .build()
            .map_err(|error| format!("Invalid pattern. {error}"))?;
        let mut parts = Vec::new();
        let mut rest = self.replace.as_str();
        if self.regex {
            while let Some((text, after)) = rest.split_once('$') {
                parts.push(Part::Text(text));
                if let Some(after) = after.strip_prefix('$') {
                    parts.push(Part::Text("$"));
                    rest = after;
                } else {
                    let count = after.bytes().take_while(u8::is_ascii_digit).count();
                    let index = after[..count]
                        .parse::<usize>()
                        .map_err(|_| "Use $1 for a capture or $$ for a dollar sign.")?;
                    if index >= re.captures_len() {
                        return Err(format!("There is no capture group {index}."));
                    }
                    parts.push(Part::Group(index));
                    rest = &after[count..];
                }
            }
        }
        parts.push(Part::Text(rest));
        Ok(Compiled {
            rules: self,
            pattern: Some(re),
            parts,
        })
    }
}

impl Compiled<'_> {
    fn substitute(&self, stem: &str) -> Result<String, String> {
        let Some(pattern) = &self.pattern else {
            return Ok(stem.to_owned());
        };
        let mut result = String::new();
        let mut end = 0;
        for (i, captures) in pattern.captures_iter(stem).enumerate() {
            if i >= 128 {
                return Err("More than 128 replacements in one name.".into());
            }
            let matched = captures.get(0).expect("a full match");
            if matched.is_empty() {
                return Err("The pattern matched zero characters.".into());
            }
            append(&mut result, &stem[end..matched.start()])?;
            for part in &self.parts {
                let piece = match part {
                    Part::Text(text) => *text,
                    Part::Group(index) => captures
                        .get(*index)
                        .ok_or_else(|| format!("Capture {index} did not match."))?
                        .as_str(),
                };
                append(&mut result, piece)?;
            }
            end = matched.end();
        }
        append(&mut result, &stem[end..])?;
        Ok(result)
    }

    pub fn name(
        &self,
        original: &str,
        position: usize,
        stamp: FileStamp,
    ) -> Result<String, String> {
        let r = self.rules;
        let split = original
            .rfind('.')
            .filter(|&i| i > 0 && !r.extension)
            .unwrap_or(original.len());
        let (stem, extension) = original.split_at(split);
        let text = self.substitute(stem)?;
        let text = match r.case {
            Case::Upper => text.to_uppercase(),
            Case::Lower => text.to_lowercase(),
            Case::Keep => text,
        };
        let text = if r.trim { text.trim() } else { &text };
        let mut result = match r.date {
            Date::Created => local_prefix(stamp.created)?,
            Date::Modified => local_prefix(stamp.modified)?,
            Date::None => String::new(),
        };
        append(&mut result, &r.prefix)?;
        let filtered: String = text.chars().filter(|&c| !r.remove.contains(c)).collect();
        append(&mut result, &filtered)?;
        append(&mut result, &r.suffix)?;
        if r.number {
            let number = r
                .start
                .checked_add(position as u64)
                .ok_or("The counter overflows.")?;
            append(&mut result, &format!("{number:0width$}", width = r.width))?;
        }
        append(&mut result, extension)?;
        validate_file_name(&result)?;
        Ok(result)
    }
}

// A valid component takes at most three UTF-8 bytes per UTF-16 unit.
// Bound intermediate captures too, before allocating a large replacement.
fn append(output: &mut String, text: &str) -> Result<(), String> {
    if text.len() > (255 * 3usize).saturating_sub(output.len()) {
        return Err("Name too long.".into());
    }
    output.push_str(text);
    Ok(())
}

fn local_prefix(filetime: u64) -> Result<String, String> {
    let seconds = (filetime / 10_000_000) as i64 - 11_644_473_600;
    let utc = DateTime::from_timestamp(seconds, 0)
        .filter(|d| filetime != 0 && (1601..=9999).contains(&d.year()))
        .ok_or("The file date is unavailable.")?;
    Ok(utc.with_timezone(&Local).format("%Y-%m-%d-").to_string())
}
