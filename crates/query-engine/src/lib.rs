//! Query language and search engine boundaries for FFinder.

#![forbid(unsafe_code)]

mod browse;
mod file_type;
mod folder_sizes;
mod folder_snapshot;
mod local;
mod overlay;
mod rank;
mod refinement;
mod rows;
mod typo;
pub use browse::{SortField, SortOrder};
pub use file_type::file_type;
pub use folder_snapshot::{MAX_FOLDER_SNAPSHOT_BYTES, SavedState, snapshot_key};
pub use local::{
    ClientQuerySplit, LocalClause, LocalDiagnostic, LocalDiagnosticKind, LocalQuery,
    QuerySpanToken, rewrite_relative_dates, scan_client_tokens, split_client_query,
};
pub use overlay::{FolderPatch, MAX_OVERLAY_ROWS, PathCheck};
use rank::{Best, Ranking};
use refinement::Candidates;
pub use rows::{FolderRows, entry_order};
use rows::{Rows, TextMatch};

use std::collections::HashMap;
use std::ops::Not;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration, is_absolute_filesystem_path};
use regex::{Regex, RegexBuilder};

const MAX_QUERY_BYTES: usize = 4096;
const MAX_TOKENS: usize = 256;
const MAX_REGEX_PATTERN_BYTES: usize = 128;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ParsedQuery {
    predicates: Vec<QueryPredicate>,
}

impl ParsedQuery {
    #[must_use]
    pub fn new(predicates: Vec<QueryPredicate>) -> Self {
        Self { predicates }
    }

    #[must_use]
    pub fn predicates(&self) -> &[QueryPredicate] {
        &self.predicates
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum QueryPredicate {
    Literal(String),
    Phrase(String),
    Regex(BoundedRegexPredicate),
    Field(FieldPredicate),
    Not(Box<QueryPredicate>),
}

impl QueryPredicate {
    #[must_use]
    pub fn literal(value: impl Into<String>) -> Self {
        Self::Literal(value.into())
    }

    #[must_use]
    pub fn phrase(value: impl Into<String>) -> Self {
        Self::Phrase(value.into())
    }

    #[must_use]
    pub fn regex(value: impl Into<String>) -> Self {
        Self::Regex(BoundedRegexPredicate::new_unchecked(value))
    }

    #[must_use]
    pub fn field(value: FieldPredicate) -> Self {
        Self::Field(value)
    }

    #[must_use]
    pub fn negated(value: QueryPredicate) -> Self {
        value.not()
    }
}

impl Not for QueryPredicate {
    type Output = Self;

    fn not(self) -> Self::Output {
        Self::Not(Box::new(self))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundedRegexPredicate {
    pattern: String,
}

impl BoundedRegexPredicate {
    fn new_unchecked(pattern: impl Into<String>) -> Self {
        Self {
            pattern: pattern.into(),
        }
    }

    fn parse(pattern: impl Into<String>) -> Option<Self> {
        let pattern = pattern.into();
        if pattern.is_empty() || pattern.len() > MAX_REGEX_PATTERN_BYTES {
            return None;
        }
        RegexBuilder::new(&pattern)
            .case_insensitive(true)
            .build()
            .ok()?;
        Some(Self { pattern })
    }

    #[must_use]
    pub fn pattern(&self) -> &str {
        &self.pattern
    }
}

/// Names for `type:` that stand for a list of file extensions.
pub const FILE_CATEGORIES: [(&str, &str); 7] = [
    (
        "document",
        "pdf,doc,docx,odt,rtf,txt,md,xls,xlsx,ods,csv,ppt,pptx,odp,epub",
    ),
    (
        "picture",
        "jpg,jpeg,png,gif,webp,bmp,svg,tif,tiff,heic,avif,ico,psd,cr2,nef,dng",
    ),
    ("video", "mp4,mkv,avi,mov,wmv,webm,m4v,mpg,mpeg,flv"),
    ("audio", "mp3,flac,wav,m4a,ogg,opus,aac,wma,aiff,mid"),
    ("archive", "zip,7z,rar,tar,gz,bz2,xz,zst,tgz,iso,cab"),
    ("app", "exe,msi,msix,appx,bat,cmd,lnk"),
    (
        "code",
        "rs,c,h,cc,cpp,hpp,cs,java,kt,go,py,rb,php,js,jsx,ts,tsx,html,css,json,xml,yaml,yml,toml,sql,sh,ps1,swift,lua",
    ),
];

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FieldPredicate {
    /// One extension, or several separated by commas.
    Extension(String),
    Path(String),
    /// Directly inside this folder.
    In(String),
    /// Inside this folder, at any depth.
    Within(String),
    Type(ItemTypePredicate),
    Size(SizePredicate),
    Modified(DatePredicate),
}

impl FieldPredicate {
    #[must_use]
    pub fn extension(value: impl Into<String>) -> Self {
        Self::Extension(value.into())
    }

    #[must_use]
    pub fn path(value: impl Into<String>) -> Self {
        Self::Path(value.into())
    }

    #[must_use]
    pub const fn item_type_file() -> Self {
        Self::Type(ItemTypePredicate::File)
    }

    #[must_use]
    pub const fn item_type_folder() -> Self {
        Self::Type(ItemTypePredicate::Folder)
    }

    #[must_use]
    pub const fn item_type_other() -> Self {
        Self::Type(ItemTypePredicate::Other)
    }

    #[must_use]
    pub const fn size(value: SizePredicate) -> Self {
        Self::Size(value)
    }

    #[must_use]
    pub const fn modified(value: DatePredicate) -> Self {
        Self::Modified(value)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ItemTypePredicate {
    File,
    Folder,
    Other,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RangeOperator {
    Eq,
    Gt,
    Gte,
    Lt,
    Lte,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SizePredicate {
    Compare { op: RangeOperator, bytes: u64 },
    RangeInclusive { min: u64, max: u64 },
}

impl SizePredicate {
    #[must_use]
    pub const fn exact(bytes: u64) -> Self {
        Self::Compare {
            op: RangeOperator::Eq,
            bytes,
        }
    }

    #[must_use]
    pub const fn range_inclusive(min: u64, max: u64) -> Self {
        Self::RangeInclusive { min, max }
    }

    fn matches(self, value: u64) -> bool {
        match self {
            Self::Compare { op, bytes } => match op {
                RangeOperator::Eq => value == bytes,
                RangeOperator::Gt => value > bytes,
                RangeOperator::Gte => value >= bytes,
                RangeOperator::Lt => value < bytes,
                RangeOperator::Lte => value <= bytes,
            },
            Self::RangeInclusive { min, max } => (min..=max).contains(&value),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DatePredicate {
    Compare { op: RangeOperator, yyyymmdd: u32 },
    RangeInclusive { min: u32, max: u32 },
}

impl DatePredicate {
    #[must_use]
    pub const fn exact(yyyymmdd: u32) -> Self {
        Self::Compare {
            op: RangeOperator::Eq,
            yyyymmdd,
        }
    }

    fn matches(self, value: u32) -> bool {
        match self {
            Self::Compare { op, yyyymmdd } => match op {
                RangeOperator::Eq => value == yyyymmdd,
                RangeOperator::Gt => value > yyyymmdd,
                RangeOperator::Gte => value >= yyyymmdd,
                RangeOperator::Lt => value < yyyymmdd,
                RangeOperator::Lte => value <= yyyymmdd,
            },
            Self::RangeInclusive { min, max } => (min..=max).contains(&value),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueryDiagnosticKind {
    EmptyQuery,
    QueryTooLong,
    TooManyTokens,
    UnterminatedQuote,
    UnknownField,
    EmptyFieldValue,
    InvalidFieldValue,
    /// `in:` or `within:` without a drive or share, which could never match.
    RelativeFolder,
    MissingNegatedTerm,
}

impl std::fmt::Display for QueryDiagnosticKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RelativeFolder => f.write_str(
                "in: and within: need a full folder path, such as C:/Projects. To match part of a path, use path:",
            ),
            other => write!(f, "{other:?}"),
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueryDiagnostic {
    kind: QueryDiagnosticKind,
    span_start: usize,
    span_end: usize,
}

impl QueryDiagnostic {
    #[must_use]
    pub const fn new(kind: QueryDiagnosticKind, span_start: usize, span_end: usize) -> Self {
        Self {
            kind,
            span_start,
            span_end,
        }
    }

    #[must_use]
    pub const fn kind(&self) -> QueryDiagnosticKind {
        self.kind
    }

    #[must_use]
    pub const fn span_start(&self) -> usize {
        self.span_start
    }

    #[must_use]
    pub const fn span_end(&self) -> usize {
        self.span_end
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LexToken {
    value: String,
    quoted: bool,
    start: usize,
    end: usize,
}

pub fn parse_query(input: &str) -> Result<ParsedQuery, QueryDiagnostic> {
    if input.is_empty() || input.trim().is_empty() {
        return Err(QueryDiagnostic::new(QueryDiagnosticKind::EmptyQuery, 0, 0));
    }
    if input.len() > MAX_QUERY_BYTES {
        return Err(QueryDiagnostic::new(
            QueryDiagnosticKind::QueryTooLong,
            MAX_QUERY_BYTES,
            input.len(),
        ));
    }

    let tokens = lex_query(input)?;
    if tokens.len() > MAX_TOKENS {
        return Err(QueryDiagnostic::new(
            QueryDiagnosticKind::TooManyTokens,
            tokens[MAX_TOKENS].start,
            tokens[MAX_TOKENS].end,
        ));
    }

    let mut predicates = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let token = &tokens[index];
        if let Some(stripped) = prefixed_negation_token(token) {
            predicates.push(QueryPredicate::negated(parse_primary(&stripped)?));
            index += 1;
        } else if is_negation_token(token) {
            let Some(next) = tokens.get(index + 1) else {
                return Err(QueryDiagnostic::new(
                    QueryDiagnosticKind::MissingNegatedTerm,
                    token.start,
                    token.end,
                ));
            };
            if is_negation_token(next) {
                return Err(QueryDiagnostic::new(
                    QueryDiagnosticKind::MissingNegatedTerm,
                    token.start,
                    next.end,
                ));
            }
            predicates.push(QueryPredicate::negated(parse_primary(next)?));
            index += 2;
        } else if token.value == "-" {
            return Err(QueryDiagnostic::new(
                QueryDiagnosticKind::MissingNegatedTerm,
                token.start,
                token.end,
            ));
        } else {
            predicates.push(parse_primary(token)?);
            index += 1;
        }
    }

    if predicates.is_empty() {
        return Err(QueryDiagnostic::new(QueryDiagnosticKind::EmptyQuery, 0, 0));
    }
    Ok(ParsedQuery::new(predicates))
}

fn lex_query(input: &str) -> Result<Vec<LexToken>, QueryDiagnostic> {
    let mut tokens = Vec::new();
    let mut cursor = 0;
    let bytes = input.as_bytes();
    while cursor < input.len() {
        while cursor < input.len() && bytes[cursor].is_ascii_whitespace() {
            cursor += 1;
        }
        if cursor >= input.len() {
            break;
        }
        let start = cursor;
        if bytes[cursor] == b'-'
            && (bytes.get(cursor + 1) == Some(&b'"')
                || attached_field_quote_start(input, cursor + 1).is_some())
        {
            // The quoted term after it can contain spaces.
            cursor += 1;
            tokens.push(LexToken {
                value: "-".to_owned(),
                quoted: false,
                start,
                end: cursor,
            });
        } else if let Some(quote_start) = attached_field_quote_start(input, cursor) {
            cursor = quote_start + 1;
            while cursor < input.len() && bytes[cursor] != b'"' {
                cursor += 1;
            }
            if cursor >= input.len() {
                return Err(QueryDiagnostic::new(
                    QueryDiagnosticKind::UnterminatedQuote,
                    quote_start,
                    input.len(),
                ));
            }
            tokens.push(LexToken {
                value: input[start..=cursor].to_owned(),
                quoted: false,
                start,
                end: cursor + 1,
            });
            cursor += 1;
        } else if bytes[cursor] == b'"' {
            cursor += 1;
            let value_start = cursor;
            while cursor < input.len() && bytes[cursor] != b'"' {
                cursor += 1;
            }
            if cursor >= input.len() {
                return Err(QueryDiagnostic::new(
                    QueryDiagnosticKind::UnterminatedQuote,
                    start,
                    input.len(),
                ));
            }
            tokens.push(LexToken {
                value: input[value_start..cursor].to_owned(),
                quoted: true,
                start,
                end: cursor + 1,
            });
            cursor += 1;
        } else {
            while cursor < input.len() && !bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            tokens.push(LexToken {
                value: input[start..cursor].to_owned(),
                quoted: false,
                start,
                end: cursor,
            });
        }
    }
    Ok(tokens)
}

fn attached_field_quote_start(input: &str, cursor: usize) -> Option<usize> {
    [
        "ext", "path", "in", "within", "type", "size", "modified", "regex",
    ]
    .iter()
    .find_map(|field| {
        let prefix = format!("{field}:\"");
        input[cursor..]
            .starts_with(&prefix)
            .then_some(cursor + field.len() + 1)
    })
}

fn parse_primary(token: &LexToken) -> Result<QueryPredicate, QueryDiagnostic> {
    if let Some((field_name, raw_value)) = split_field(token) {
        let raw_value = unquote_attached_field_value(raw_value);
        if raw_value.is_empty() {
            return Err(QueryDiagnostic::new(
                QueryDiagnosticKind::EmptyFieldValue,
                token.start,
                token.end,
            ));
        }
        if field_name == "regex" {
            return parse_regex_predicate(token, raw_value);
        }
        return parse_field(token, field_name, raw_value).map(QueryPredicate::field);
    }

    if token.quoted {
        Ok(QueryPredicate::phrase(token.value.clone()))
    } else if let Some((field_name, _)) = token.value.split_once(':') {
        let end = token.start + field_name.len();
        Err(QueryDiagnostic::new(
            QueryDiagnosticKind::UnknownField,
            token.start,
            end,
        ))
    } else {
        Ok(QueryPredicate::literal(token.value.clone()))
    }
}

fn split_field(token: &LexToken) -> Option<(&str, &str)> {
    if token.quoted {
        return None;
    }
    let (field, value) = token.value.split_once(':')?;
    match field {
        "ext" | "path" | "in" | "within" | "type" | "size" | "modified" | "regex" => {
            Some((field, value))
        }
        _ => None,
    }
}

fn parse_regex_predicate(
    token: &LexToken,
    raw_value: &str,
) -> Result<QueryPredicate, QueryDiagnostic> {
    BoundedRegexPredicate::parse(raw_value.to_owned())
        .map(QueryPredicate::Regex)
        .ok_or_else(|| invalid_field_value(token))
}

fn parse_field(
    token: &LexToken,
    field_name: &str,
    raw_value: &str,
) -> Result<FieldPredicate, QueryDiagnostic> {
    match field_name {
        "ext" => Ok(FieldPredicate::extension(raw_value.trim_start_matches('.'))),
        "path" => Ok(FieldPredicate::path(raw_value)),
        "in" | "within" if !is_full_folder_path(raw_value) => Err(QueryDiagnostic::new(
            QueryDiagnosticKind::RelativeFolder,
            token.start,
            token.end,
        )),
        "in" => Ok(FieldPredicate::In(raw_value.to_owned())),
        "within" => Ok(FieldPredicate::Within(raw_value.to_owned())),
        "type" => match raw_value {
            "file" => Ok(FieldPredicate::item_type_file()),
            "folder" | "directory" => Ok(FieldPredicate::item_type_folder()),
            "other" => Ok(FieldPredicate::item_type_other()),
            _ => FILE_CATEGORIES
                .iter()
                .find(|(name, _)| *name == raw_value)
                .map(|(_, extensions)| FieldPredicate::extension(*extensions))
                .ok_or_else(|| invalid_field_value(token)),
        },
        "size" => parse_size_predicate(raw_value)
            .map(FieldPredicate::size)
            .ok_or_else(|| invalid_field_value(token)),
        "modified" => parse_date_predicate(raw_value)
            .map(FieldPredicate::modified)
            .ok_or_else(|| invalid_field_value(token)),
        _ => unreachable!("field name already validated"),
    }
}

/// A drive without a slash, such as `C:`, stands for the whole drive.
fn is_full_folder_path(raw: &str) -> bool {
    let folder = format!("{}\\", raw.trim_end_matches(['/', '\\']));
    is_absolute_filesystem_path(std::path::Path::new(&folder))
}

/// Words for `size:` and the smallest size that they stand for.
const SIZE_WORDS: [(&str, u64); 2] = [("big", 100_000_000), ("huge", 1_000_000_000)];

fn parse_size_predicate(raw: &str) -> Option<SizePredicate> {
    if raw == "empty" {
        return Some(SizePredicate::exact(0));
    }
    if let Some((_, bytes)) = SIZE_WORDS.iter().find(|(word, _)| *word == raw) {
        return Some(SizePredicate::Compare {
            op: RangeOperator::Gte,
            bytes: *bytes,
        });
    }
    if let Some((min, max)) = raw.split_once("..") {
        return Some(SizePredicate::RangeInclusive {
            min: parse_bytes(min)?,
            max: parse_bytes(max)?,
        });
    }
    let (op, value) = parse_range_operator(raw);
    Some(SizePredicate::Compare {
        op,
        bytes: parse_bytes(value)?,
    })
}

/// Bytes, or a number with a decimal unit such as `1.5GB`.
fn parse_bytes(raw: &str) -> Option<u64> {
    let digits = raw.trim_end_matches(|letter: char| letter.is_ascii_alphabetic());
    let unit = match raw[digits.len()..].to_ascii_lowercase().as_str() {
        "" => return raw.parse().ok(),
        "b" => 1.0,
        "kb" => 1e3,
        "mb" => 1e6,
        "gb" => 1e9,
        "tb" => 1e12,
        _ => return None,
    };
    let number = digits.parse::<f64>().ok().filter(|number| *number >= 0.0)?;
    Some((number * unit).round() as u64)
}

/// Words for `modified:` that stand for days up to and including `today`.
fn recent_days(word: &str, today: chrono::NaiveDate) -> Option<DatePredicate> {
    let (first, last) = match word {
        "today" => (0, 0),
        "yesterday" => (1, 1),
        "week" => (6, 0),
        "month" => (29, 0),
        "year" => (364, 0),
        _ => return None,
    };
    let day = |ago| {
        let day = today.checked_sub_days(chrono::Days::new(ago))?;
        day.format("%Y%m%d").to_string().parse().ok()
    };
    Some(DatePredicate::RangeInclusive {
        min: day(first)?,
        max: day(last)?,
    })
}

fn parse_date_predicate(raw: &str) -> Option<DatePredicate> {
    if let Some(days) = recent_days(raw, chrono::Local::now().date_naive()) {
        return Some(days);
    }
    if let Some((min, max)) = raw.split_once("..") {
        return Some(DatePredicate::RangeInclusive {
            min: parse_yyyymmdd(min)?,
            max: parse_yyyymmdd(max)?,
        });
    }
    let (op, value) = parse_range_operator(raw);
    Some(DatePredicate::Compare {
        op,
        yyyymmdd: parse_yyyymmdd(value)?,
    })
}

fn parse_range_operator(raw: &str) -> (RangeOperator, &str) {
    if let Some(value) = raw.strip_prefix(">=") {
        (RangeOperator::Gte, value)
    } else if let Some(value) = raw.strip_prefix("<=") {
        (RangeOperator::Lte, value)
    } else if let Some(value) = raw.strip_prefix('>') {
        (RangeOperator::Gt, value)
    } else if let Some(value) = raw.strip_prefix('<') {
        (RangeOperator::Lt, value)
    } else {
        (RangeOperator::Eq, raw)
    }
}

fn parse_yyyymmdd(raw: &str) -> Option<u32> {
    let expected = |(at, byte): (usize, u8)| match at {
        4 | 7 => byte == b'-',
        _ => byte.is_ascii_digit(),
    };
    if raw.len() != 10 || !raw.bytes().enumerate().all(expected) {
        return None;
    }
    let year = raw[0..4].parse::<u32>().ok()?;
    let month = raw[5..7].parse::<u32>().ok()?;
    let day = raw[8..10].parse::<u32>().ok()?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(year * 10_000 + month * 100 + day)
}

fn invalid_field_value(token: &LexToken) -> QueryDiagnostic {
    QueryDiagnostic::new(
        QueryDiagnosticKind::InvalidFieldValue,
        token.start,
        token.end,
    )
}

fn unquote_attached_field_value(raw: &str) -> &str {
    raw.strip_prefix('"')
        .and_then(|value| value.strip_suffix('"'))
        .unwrap_or(raw)
}

fn is_negation_token(token: &LexToken) -> bool {
    !token.quoted && (token.value == "-" || token.value == "NOT")
}

fn prefixed_negation_token(token: &LexToken) -> Option<LexToken> {
    if token.quoted || token.value == "-" || !token.value.starts_with('-') {
        return None;
    }
    Some(LexToken {
        value: token.value[1..].to_owned(),
        quoted: false,
        start: token.start + 1,
        end: token.end,
    })
}

/// Seconds since 1970 in UTC. Zero means that the time is not known.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct FileTimes {
    pub modified: u32,
    pub created: u32,
}

impl FileTimes {
    /// The local day of creation, in the form of `modified_yyyymmdd`.
    #[must_use]
    pub fn created_yyyymmdd(self) -> Option<u32> {
        if self.created == 0 {
            return None;
        }
        let created = chrono::DateTime::from_timestamp(self.created.into(), 0)?;
        let day = created.with_timezone(&chrono::Local).format("%Y%m%d");
        day.to_string().parse().ok()
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchDocument {
    item_id: ItemId,
    path: Box<str>,
    normalized_path: Box<str>,
    // Filesystem rows use the final path component. Other sources can supply an alias.
    alias: Option<Box<str>>,
    kind: ItemKind,
    size_bytes: u64,
    // The local day, for `modified:` filters.
    modified_yyyymmdd: u32,
    times: FileTimes,
    source: Arc<SearchResultSource>,
}

impl SearchDocument {
    #[must_use]
    pub fn new(
        item_id: ItemId,
        path: impl AsRef<str>,
        name: impl AsRef<str>,
        kind: ItemKind,
        size_bytes: u64,
        modified_yyyymmdd: u32,
    ) -> Self {
        Self::new_with_source(
            item_id,
            path,
            name,
            kind,
            size_bytes,
            modified_yyyymmdd,
            SearchResultSource::Unknown,
        )
    }

    #[must_use]
    pub fn new_with_source(
        item_id: ItemId,
        path: impl AsRef<str>,
        name: impl AsRef<str>,
        kind: ItemKind,
        size_bytes: u64,
        modified_yyyymmdd: u32,
        source: impl Into<Arc<SearchResultSource>>,
    ) -> Self {
        let path = path.as_ref();
        let normalized_path = normalize_path(path).into_boxed_str();
        let alias = (path.rsplit(['/', '\\']).next() != Some(name.as_ref()))
            .then(|| normalize_text(name.as_ref()).into_boxed_str());
        Self {
            item_id,
            normalized_path,
            path: path.into(),
            alias,
            kind,
            size_bytes,
            modified_yyyymmdd,
            times: FileTimes::default(),
            source: source.into(),
        }
    }

    #[must_use]
    pub fn with_times(mut self, times: FileTimes) -> Self {
        self.times = times;
        self
    }

    #[must_use]
    pub const fn item_id(&self) -> ItemId {
        self.item_id
    }

    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    #[must_use]
    pub fn source(&self) -> &SearchResultSource {
        &self.source
    }

    #[must_use]
    pub fn is_folder(&self) -> bool {
        self.kind == ItemKind::Directory
    }
}

pub const INDEX_BYTES_BUDGET: usize = 768 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct QueryEngine {
    generation: SnapshotGeneration,
    partitions: Vec<Arc<Partition>>,
}

/// An immutable, source-local index. Queries share it between generations.
#[derive(Debug)]
struct Partition {
    estimated_bytes: usize,
    provisional: bool,
    /// Visible files in path order.
    files: Vec<u32>,
    /// Sorted rows replaced or removed since the last full scan.
    hidden: Vec<u32>,
    /// `files` in the last requested order, kept so scrolling never sorts.
    sorted: Mutex<Option<(SortField, Arc<[u32]>)>>,
    /// The last complete set of matches for a simple word, before ranking.
    refinement: Mutex<Option<Arc<Candidates>>>,
    /// Key of the snapshot that holds `rows`, or 0. Updates share it.
    saved_as: Arc<AtomicU64>,
    folder_sizes: folder_sizes::FolderSizes,
    rows: Arc<Rows>,
}

impl QueryEngine {
    #[must_use]
    pub fn generation(&self) -> SnapshotGeneration {
        self.generation
    }

    #[must_use]
    pub fn available_budget(&self, id: &str) -> usize {
        self.partitions
            .iter()
            .filter(|part| part.folder_id() != Some(id))
            .fold(INDEX_BYTES_BUDGET, |budget, part| {
                budget.saturating_sub(part.estimated_bytes)
            })
    }

    pub fn documents(&self) -> impl Iterator<Item = SearchDocument> + '_ {
        self.partitions
            .iter()
            .flat_map(|part| part.visible().map(|row| part.rows.document(row)))
    }

    #[must_use]
    pub fn build(generation: SnapshotGeneration, documents: Vec<SearchDocument>) -> Self {
        let mut partitions = Vec::new();
        // Partitions keep the input order even if callers interleave roots.
        let mut run = FolderRows::default();
        for doc in documents {
            if run.is_full() || (!run.is_empty() && run.rows.source != doc.source) {
                partitions.push(Arc::new(Partition::build(std::mem::take(&mut run))));
            }
            run.push(&doc);
        }
        if !run.is_empty() {
            partitions.push(Arc::new(Partition::build(run)));
        }
        Self {
            generation,
            partitions,
        }
    }

    #[must_use]
    pub fn within_budget(&self) -> bool {
        self.estimated_bytes() <= INDEX_BYTES_BUDGET
    }

    /// Lets small updates through when full scans already fill the budget.
    /// The next full scan returns to the normal limit.
    #[must_use]
    pub fn within_update_budget(&self) -> bool {
        self.estimated_bytes() <= INDEX_BYTES_BUDGET + INDEX_BYTES_BUDGET / 16
    }

    fn estimated_bytes(&self) -> usize {
        self.partitions.iter().map(|p| p.estimated_bytes).sum()
    }

    #[must_use]
    pub fn folder_row_count(&self, id: &str) -> Option<usize> {
        let mut parts = self
            .partitions
            .iter()
            .filter(|part| part.folder_id() == Some(id))
            .peekable();
        parts.peek()?;
        Some(parts.map(|part| part.rows.len() - part.hidden.len()).sum())
    }

    /// Replace or remove a folder while retaining the other roots and
    /// the first position of this folder in the result ordering.
    #[must_use]
    pub fn replace_folder(
        &self,
        generation: SnapshotGeneration,
        id: &str,
        documents: impl Into<FolderRows>,
    ) -> Self {
        let part = Partition::build(documents.into());
        let mut matches = self
            .partitions
            .iter()
            .filter(|part| part.folder_id() == Some(id));
        let identical = match matches.next() {
            None => part.rows.len() == 0,
            Some(old) => {
                !old.provisional
                    && old.hidden.is_empty()
                    && old.rows == part.rows
                    && matches.next().is_none()
            }
        };
        if identical {
            return self.clone();
        }
        self.with_folder(generation, id, part)
    }

    #[must_use]
    pub fn rebuild_folder(
        &self,
        generation: SnapshotGeneration,
        id: &str,
        documents: impl Into<FolderRows>,
    ) -> Self {
        self.with_folder(generation, id, Partition::build(documents.into()))
    }

    fn with_folder(&self, generation: SnapshotGeneration, id: &str, folder: Partition) -> Self {
        let mut partitions = Vec::with_capacity(self.partitions.len() + 1);
        let mut position = None;
        for part in &self.partitions {
            if part.folder_id() == Some(id) {
                position.get_or_insert(partitions.len());
            } else {
                partitions.push(Arc::clone(part));
            }
        }
        if folder.rows.len() > 0 {
            partitions.insert(position.unwrap_or(partitions.len()), Arc::new(folder));
        }
        Self {
            generation,
            partitions,
        }
    }
}

impl Partition {
    fn is_hidden(&self, row: u32) -> bool {
        self.hidden.binary_search(&row).is_ok()
    }

    fn visible(&self) -> impl Iterator<Item = u32> + '_ {
        let mut hidden = self.hidden.iter().copied().peekable();
        (0..self.rows.len() as u32).filter(move |row| hidden.next_if_eq(row).is_none())
    }

    fn folder_id(&self) -> Option<&str> {
        match &*self.rows.source {
            SearchResultSource::FolderRoot { id } => Some(id),
            _ => None,
        }
    }

    fn build(rows: FolderRows) -> Self {
        let rows = rows.finish();
        Self {
            estimated_bytes: rows.bytes(),
            provisional: false,
            files: Self::file_order(&rows),
            hidden: Vec::new(),
            sorted: Mutex::default(),
            refinement: Mutex::default(),
            saved_as: Arc::default(),
            folder_sizes: folder_sizes::FolderSizes::new(&rows),
            rows: Arc::new(rows),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PageRequest {
    offset: usize,
    limit: usize,
    sort: Option<SortOrder>,
}

impl PageRequest {
    #[must_use]
    pub const fn new(offset: usize, limit: usize) -> Self {
        Self {
            offset,
            limit,
            sort: None,
        }
    }

    /// Without an order, each folder root is listed in path order.
    #[must_use]
    pub const fn sorted(mut self, sort: Option<SortOrder>) -> Self {
        self.sort = sort;
        self
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchResultRow {
    metadata: Option<ResultMetadata>,
    item_id: ItemId,
    path: String,
    source: SearchResultSource,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ResultMetadata {
    pub kind: ItemKind,
    pub size_bytes: u64,
    pub modified_yyyymmdd: u32,
    pub times: FileTimes,
}

impl SearchResultRow {
    #[must_use]
    pub fn with_metadata(
        mut self,
        kind: ItemKind,
        size_bytes: u64,
        modified_yyyymmdd: u32,
    ) -> Self {
        self.metadata = Some(ResultMetadata {
            kind,
            size_bytes,
            modified_yyyymmdd,
            times: FileTimes::default(),
        });
        self
    }

    /// Has no effect on a row without metadata.
    #[must_use]
    pub fn with_times(mut self, times: FileTimes) -> Self {
        if let Some(metadata) = &mut self.metadata {
            metadata.times = times;
        }
        self
    }
    #[must_use]
    pub fn metadata(&self) -> Option<ResultMetadata> {
        self.metadata
    }

    #[must_use]
    pub fn new(item_id: ItemId, path: impl Into<String>) -> Self {
        Self::new_with_source(item_id, path, SearchResultSource::Unknown)
    }

    #[must_use]
    pub fn new_with_source(
        item_id: ItemId,
        path: impl Into<String>,
        source: SearchResultSource,
    ) -> Self {
        Self {
            item_id,
            path: path.into(),
            source,
            metadata: None,
        }
    }

    #[must_use]
    pub const fn item_id(&self) -> ItemId {
        self.item_id
    }

    #[must_use]
    pub fn path(&self) -> &str {
        &self.path
    }

    #[must_use]
    pub const fn source(&self) -> &SearchResultSource {
        &self.source
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SearchResultSource {
    Unknown,
    Volume { root: String },
    FolderRoot { id: String },
}

impl SearchResultSource {
    #[must_use]
    pub fn volume(root: impl Into<String>) -> Self {
        Self::Volume { root: root.into() }
    }

    #[must_use]
    pub fn folder_root(id: impl Into<String>) -> Self {
        Self::FolderRoot { id: id.into() }
    }

    #[must_use]
    pub fn label(&self) -> &str {
        match self {
            Self::Unknown => "unknown",
            Self::Volume { root } => root,
            Self::FolderRoot { id } => id,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SearchResultPage {
    generation: SnapshotGeneration,
    rows: Vec<SearchResultRow>,
    next_offset: Option<usize>,
}

impl SearchResultPage {
    #[must_use]
    pub const fn new(
        generation: SnapshotGeneration,
        rows: Vec<SearchResultRow>,
        next_offset: Option<usize>,
    ) -> Self {
        Self {
            generation,
            rows,
            next_offset,
        }
    }

    #[must_use]
    pub const fn generation(&self) -> SnapshotGeneration {
        self.generation
    }

    #[must_use]
    pub fn rows(&self) -> &[SearchResultRow] {
        &self.rows
    }

    #[must_use]
    pub fn item_ids(&self) -> Vec<ItemId> {
        self.rows.iter().map(SearchResultRow::item_id).collect()
    }

    #[must_use]
    pub const fn next_offset(&self) -> Option<usize> {
        self.next_offset
    }
}

#[derive(Debug, Default)]
pub struct CancellationToken {
    cancelled: AtomicBool,
    remaining_checks: Option<AtomicUsize>,
}

impl CancellationToken {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            remaining_checks: None,
        }
    }

    #[must_use]
    pub const fn with_check_budget(checks: usize) -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            remaining_checks: Some(AtomicUsize::new(checks)),
        }
    }

    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }

    // Renamed to try_update in newer Rust versions than this project requires.
    #[allow(deprecated)]
    fn check(&self) -> Result<(), QueryEvaluationError> {
        if self.cancelled.load(Ordering::Relaxed) {
            return Err(QueryEvaluationError::Cancelled);
        }
        if let Some(remaining) = &self.remaining_checks
            && remaining
                .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |value| {
                    value.checked_sub(1)
                })
                .is_err()
        {
            return Err(QueryEvaluationError::Cancelled);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum QueryEvaluationError {
    Cancelled,
}

pub fn evaluate_query(
    engine: &QueryEngine,
    query: &ParsedQuery,
    page: PageRequest,
    cancellation: &CancellationToken,
) -> Result<SearchResultPage, QueryEvaluationError> {
    evaluate_query_with_metrics(engine, query, page, cancellation).map(|(page, _)| page)
}

/// A search as a person expects it. The paths in `preferred` come first if
/// their names match. If nothing matches, a typo is corrected, and the words
/// that were used instead are returned.
pub fn evaluate_search(
    engine: &QueryEngine,
    query: &ParsedQuery,
    page: PageRequest,
    preferred: &[String],
    cancellation: &CancellationToken,
) -> Result<(SearchResultPage, Option<String>), QueryEvaluationError> {
    let found = evaluate(engine, query, page, preferred, cancellation)?;
    // A continuation carries the original query, including any typo. Only
    // correct when the exact query has no hits anywhere in the index.
    if found.matched == 0
        && let Some((query, words)) = typo::correct(engine, query, cancellation)?
    {
        let corrected = evaluate(engine, &query, page, preferred, cancellation)?;
        if corrected.matched > 0 {
            return Ok((corrected.finish(cancellation)?.0, Some(words)));
        }
    }
    Ok((found.finish(cancellation)?.0, None))
}

pub fn evaluate_query_with_metrics(
    engine: &QueryEngine,
    query: &ParsedQuery,
    page: PageRequest,
    cancellation: &CancellationToken,
) -> Result<(SearchResultPage, QueryEvaluationMetrics), QueryEvaluationError> {
    evaluate(engine, query, page, &[], cancellation)?.finish(cancellation)
}

struct Evaluation<'a> {
    page: SearchResultPage,
    matched: usize,
    metrics: QueryEvaluationMetrics,
    updates: Vec<(&'a Partition, Candidates)>,
}

impl Evaluation<'_> {
    fn finish(
        self,
        cancellation: &CancellationToken,
    ) -> Result<(SearchResultPage, QueryEvaluationMetrics), QueryEvaluationError> {
        // Even a completed partition must wait for the other partitions,
        // sorting and a possible typo correction to succeed.
        cancellation.check()?;
        for (partition, candidates) in self.updates {
            *partition
                .refinement
                .lock()
                .unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(candidates));
        }
        Ok((self.page, self.metrics))
    }
}

fn evaluate<'a>(
    engine: &'a QueryEngine,
    query: &ParsedQuery,
    page: PageRequest,
    preferred: &[String],
    cancellation: &CancellationToken,
) -> Result<Evaluation<'a>, QueryEvaluationError> {
    let mut metrics = QueryEvaluationMetrics::default();
    cancellation.check()?;
    let mut found = Vec::new();
    let mut matched = 0usize;
    let mut path = String::new();
    let end = page.offset.saturating_add(page.limit);
    let predicates: Vec<_> = query.predicates().iter().map(normalize_predicate).collect();
    let word = refinement::eligible_word(&predicates, page);
    let mut updates = Vec::new();
    let by_match = page.sort.filter(|sort| sort.field == SortField::Relevance);
    let ranking = by_match.map(|_| Ranking::new(&predicates));
    let mut best = by_match.map(|sort| Best::new(end, sort.descending));
    'partitions: for (part, partition) in engine.partitions.iter().enumerate() {
        let rows = &*partition.rows;
        let word = word.filter(|_| refinement::reserved_bytes(rows.len()) > 0);
        let previous = word.and_then(|word| partition.narrowing(engine.generation, word));
        let mut candidates = word.map(|_| Vec::new());
        // Checks of distinct names come first. They need no text per row.
        let mut names = Vec::new();
        let mut others = Vec::new();
        for predicate in predicates.iter().filter(|_| previous.is_none()) {
            cancellation.check()?;
            match RowCheck::new(predicate, rows) {
                check @ (RowCheck::Text(_)
                | RowCheck::Extension(_)
                | RowCheck::In(_)
                | RowCheck::Within(_)) => {
                    names.push(check);
                }
                check => others.push(check),
            }
        }
        let mut scores = ranking
            .as_ref()
            .map(|ranking| ranking.scores(rows, preferred));
        let count = previous
            .as_ref()
            .map_or(rows.len(), |old| old.matches.len());
        for at in 0..count {
            cancellation.check()?;
            let row = if let (Some(previous), Some(word)) = (&previous, word) {
                let row = previous.matches[at];
                if !rows.contains_word(row, word) {
                    continue;
                }
                row
            } else {
                let row = at as u32;
                if !names
                    .iter()
                    .all(|check| check.matches(partition, row, &mut path))
                    || partition.is_hidden(row)
                {
                    continue;
                }
                row
            };
            metrics.evaluated_documents += 1;
            if !others
                .iter()
                .all(|check| check.matches(partition, row, &mut path))
            {
                continue;
            }
            if let Some(matches) = &mut candidates {
                if matches.len() == refinement::MAX_MATCHES {
                    candidates = None;
                } else {
                    matches.push(row);
                }
            }
            // With an order the first row can be anywhere, so every match counts.
            if let (Some(best), Some(scores)) = (&mut best, &mut scores) {
                best.add(scores.of(row), (part as u32, row));
            } else if page.sort.is_some() || (page.offset..end).contains(&matched) {
                found.push((part as u32, row));
            }
            matched += 1;
            // One match past the page is enough to know a next page exists.
            if page.sort.is_none() && matched > end {
                break 'partitions;
            }
        }
        if let (Some(word), Some(matches)) = (word, candidates) {
            updates.push((
                &**partition,
                Candidates {
                    generation: engine.generation,
                    word: word.into(),
                    matches: matches.into_boxed_slice(),
                },
            ));
        }
    }
    if let Some(best) = best {
        found = best.finish(page.offset);
    } else if let Some(sort) = page.sort {
        cancellation.check()?;
        // Rows are compared many times, so numbers are read only once.
        let numeric = matches!(
            sort.field,
            SortField::Size | SortField::Modified | SortField::Created | SortField::Kind
        );
        let rest = SortOrder {
            field: if numeric { SortField::Path } else { sort.field },
            ..sort
        };
        let mut keyed: Vec<_> = found
            .into_iter()
            .map(|(part, row)| {
                let partition = &engine.partitions[part as usize];
                let key = if numeric {
                    partition.number(row, sort.field)
                } else {
                    0
                };
                (if sort.descending { !key } else { key }, (part, row))
            })
            .collect();
        // The position separates otherwise equal rows, so pages never repeat
        // or skip one.
        let order = |a: &(u64, (u32, u32)), b: &(u64, (u32, u32))| {
            a.0.cmp(&b.0)
                .then_with(|| engine.compare(a.1, b.1, rest))
                .then(a.1.cmp(&b.1))
        };
        if end < keyed.len() {
            keyed.select_nth_unstable_by(end, order);
            keyed.truncate(end);
        }
        if (1..keyed.len()).contains(&page.offset) {
            keyed.select_nth_unstable_by(page.offset, order);
        }
        if let Some(page) = keyed.get_mut(page.offset..) {
            page.sort_unstable_by(order);
        }
        found = keyed.into_iter().skip(page.offset).map(|r| r.1).collect();
    }
    let rows = found
        .iter()
        .map(|(part, row)| engine.partitions[*part as usize].result_row(*row))
        .collect();
    let next_offset = (end < matched).then_some(end);
    Ok(Evaluation {
        page: SearchResultPage::new(engine.generation, rows, next_offset),
        matched,
        metrics,
        updates,
    })
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct QueryEvaluationMetrics {
    pub evaluated_documents: usize,
}

/// Normalizes predicate text once per query, as `RowCheck` expects.
fn normalize_predicate(predicate: &QueryPredicate) -> QueryPredicate {
    match predicate {
        QueryPredicate::Literal(value) => QueryPredicate::Literal(normalize_path(value)),
        QueryPredicate::Phrase(value) => QueryPredicate::Phrase(normalize_path(value)),
        QueryPredicate::Field(FieldPredicate::Path(value)) => {
            QueryPredicate::Field(FieldPredicate::Path(normalize_path(value)))
        }
        QueryPredicate::Field(FieldPredicate::In(value)) => {
            QueryPredicate::Field(FieldPredicate::In(normalize_folder(value)))
        }
        QueryPredicate::Field(FieldPredicate::Within(value)) => {
            QueryPredicate::Field(FieldPredicate::Within(normalize_folder(value)))
        }
        QueryPredicate::Field(FieldPredicate::Extension(value)) => QueryPredicate::Field(
            FieldPredicate::Extension(normalize_text(value.trim_start_matches('.'))),
        ),
        QueryPredicate::Not(inner) => QueryPredicate::Not(Box::new(normalize_predicate(inner))),
        other => other.clone(),
    }
}

fn normalize_folder(path: &str) -> String {
    format!("{}/", normalize_path(path).trim_end_matches('/'))
}

/// A predicate prepared for the rows of one partition.
enum RowCheck {
    Text(TextMatch),
    /// Directly inside this folder of the partition, if it is there.
    In(Option<u32>),
    /// Whether each folder of the partition is this one or inside it.
    Within(Vec<bool>),
    /// One answer for every distinct name.
    Extension(Vec<bool>),
    /// `None` when the pattern is too expensive.
    Regex(Option<Regex>),
    Type(ItemKind),
    Size(SizePredicate),
    Modified(DatePredicate),
    Not(Box<RowCheck>),
}

impl RowCheck {
    /// Expects normalized text.
    fn new(predicate: &QueryPredicate, rows: &Rows) -> Self {
        match predicate {
            QueryPredicate::Literal(value) | QueryPredicate::Phrase(value) => {
                Self::Text(TextMatch::new(rows, value, true))
            }
            QueryPredicate::Field(FieldPredicate::Path(value)) => {
                Self::Text(TextMatch::new(rows, value, false))
            }
            QueryPredicate::Field(FieldPredicate::In(value)) => Self::In(rows.folder(value)),
            QueryPredicate::Field(FieldPredicate::Within(value)) => {
                Self::Within(rows.folders_within(value))
            }
            QueryPredicate::Field(FieldPredicate::Extension(value)) => {
                let wanted: Vec<_> = value
                    .split(',')
                    .map(|extension| extension.trim_start_matches('.'))
                    .collect();
                Self::Extension(rows.names.matching(|name| {
                    wanted.contains(&name.rsplit_once('.').map_or("", |(_, extension)| extension))
                }))
            }
            QueryPredicate::Regex(value) => Self::Regex(
                RegexBuilder::new(value.pattern())
                    .case_insensitive(true)
                    .build()
                    .ok(),
            ),
            QueryPredicate::Field(FieldPredicate::Type(kind)) => Self::Type(match kind {
                ItemTypePredicate::File => ItemKind::File,
                ItemTypePredicate::Folder => ItemKind::Directory,
                ItemTypePredicate::Other => ItemKind::Other,
            }),
            QueryPredicate::Field(FieldPredicate::Size(size)) => Self::Size(*size),
            QueryPredicate::Field(FieldPredicate::Modified(days)) => Self::Modified(*days),
            QueryPredicate::Not(inner) => Self::Not(Box::new(Self::new(inner, rows))),
        }
    }

    /// `path` is a buffer that is reused between rows.
    fn matches(&self, part: &Partition, row: u32, path: &mut String) -> bool {
        let rows = &*part.rows;
        let at = row as usize;
        match self {
            Self::Text(text) => text.matches(rows, row),
            Self::In(folder) => *folder == Some(rows.folders[at]),
            Self::Within(folders) => folders[rows.folders[at] as usize],
            Self::Extension(names) => names[rows.display_name(row) as usize],
            Self::Regex(None) => false,
            Self::Regex(Some(regex)) => {
                regex.is_match(rows.names.folded(rows.display_name(row))) || {
                    rows.folded_path(row, path);
                    regex.is_match(path)
                }
            }
            Self::Type(kind) => rows.kinds[at] == *kind,
            Self::Size(size) => size.matches(part.size(row)),
            Self::Modified(days) => days.matches(rows.days[at]),
            Self::Not(inner) => !inner.matches(part, row, path),
        }
    }
}

pub fn synthetic_corpus(size: &str) -> Vec<SearchDocument> {
    let count = match size {
        "small" => 16,
        "medium" => 256,
        "large" => 4096,
        _ => 0,
    };
    (0..count)
        .map(|index| {
            SearchDocument::new(
                ItemId::new((index + 1) as u64),
                format!("C:/fixture/{index:04}/file-{index:04}.txt"),
                format!("file-{index:04}.txt"),
                ItemKind::File,
                index as u64,
                20260701 + (index % 28) as u32,
            )
        })
        .collect()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QueryBenchmarkReport {
    pub corpus: String,
    pub documents: usize,
    pub sample_query: String,
    pub matched_documents: usize,
    pub evaluated_documents: usize,
    pub max_evaluated_documents: usize,
}

impl QueryBenchmarkReport {
    #[must_use]
    pub const fn within_budget(&self) -> bool {
        self.evaluated_documents <= self.max_evaluated_documents
    }
}

pub fn benchmark_synthetic_corpus(size: &str) -> Option<QueryBenchmarkReport> {
    let documents = synthetic_corpus(size);
    if documents.is_empty() {
        return None;
    }
    let max_evaluated_documents = documents.len();
    benchmark_synthetic_corpus_with_budget(size, max_evaluated_documents)
}

pub fn benchmark_synthetic_corpus_with_budget(
    size: &str,
    max_evaluated_documents: usize,
) -> Option<QueryBenchmarkReport> {
    let documents = synthetic_corpus(size);
    if documents.is_empty() {
        return None;
    }
    let engine = QueryEngine::build(SnapshotGeneration::new(1), documents);
    let query = parse_query("file ext:txt type:file").ok()?;
    let (page, metrics) = evaluate_query_with_metrics(
        &engine,
        &query,
        PageRequest::new(0, usize::MAX),
        &CancellationToken::new(),
    )
    .ok()?;
    Some(QueryBenchmarkReport {
        corpus: size.to_owned(),
        documents: engine.documents().count(),
        sample_query: "file ext:txt type:file".to_owned(),
        matched_documents: page.rows.len(),
        evaluated_documents: metrics.evaluated_documents,
        max_evaluated_documents,
    })
}

#[must_use]
pub fn v1_query_benchmark_reports() -> Vec<QueryBenchmarkReport> {
    [("small", 16), ("medium", 256), ("large", 4096)]
        .into_iter()
        .filter_map(|(size, budget)| benchmark_synthetic_corpus_with_budget(size, budget))
        .collect()
}

#[must_use]
pub fn v1_regex_benchmark_reports() -> Vec<QueryBenchmarkReport> {
    [("small", 16), ("medium", 256), ("large", 4096)]
        .into_iter()
        .filter_map(|(size, budget)| benchmark_regex_synthetic_corpus_with_budget(size, budget))
        .collect()
}

fn benchmark_regex_synthetic_corpus_with_budget(
    size: &str,
    max_evaluated_documents: usize,
) -> Option<QueryBenchmarkReport> {
    let documents = synthetic_corpus(size);
    if documents.is_empty() {
        return None;
    }
    let engine = QueryEngine::build(SnapshotGeneration::new(1), documents);
    let query = parse_query(r#"regex:"^file-[0-9]+\.txt$" type:file"#).ok()?;
    let (page, metrics) = evaluate_query_with_metrics(
        &engine,
        &query,
        PageRequest::new(0, usize::MAX),
        &CancellationToken::new(),
    )
    .ok()?;
    Some(QueryBenchmarkReport {
        corpus: size.to_owned(),
        documents: engine.documents().count(),
        sample_query: r#"regex:"^file-[0-9]+\.txt$" type:file"#.to_owned(),
        matched_documents: page.rows.len(),
        evaluated_documents: metrics.evaluated_documents,
        max_evaluated_documents,
    })
}

#[must_use]
pub fn normalize_text(value: &str) -> String {
    value.chars().flat_map(char::to_lowercase).collect()
}

#[must_use]
pub fn normalize_path(value: &str) -> String {
    normalize_text(value).replace('\\', "/")
}

#[cfg(test)]
mod plain_filters {
    use super::*;

    #[test]
    fn date_words_count_back_from_today() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 3, 1).unwrap();
        for (word, min, max) in [
            ("today", 20260301, 20260301),
            ("yesterday", 20260228, 20260228),
            ("week", 20260223, 20260301),
            ("month", 20260131, 20260301),
            ("year", 20250302, 20260301),
        ] {
            let expected = DatePredicate::RangeInclusive { min, max };
            assert_eq!(recent_days(word, today), Some(expected), "{word}");
            assert!(parse_query(&format!("modified:{word}")).is_ok());
        }
        assert_eq!(recent_days("soon", today), None);
        assert!(parse_query("modified:soon").is_err());
    }

    #[test]
    fn a_folder_filter_finds_only_direct_contents() {
        let documents = [
            ("C:/Work/a.txt", ItemKind::File, 5),
            ("C:/Work/Plans", ItemKind::Directory, 0),
            ("C:/Work/Plans/b.txt", ItemKind::File, 200_000_000),
            ("C:/top.txt", ItemKind::File, 0),
            ("D:/Work/c.txt", ItemKind::File, 1),
        ];
        let documents = documents
            .iter()
            .enumerate()
            .map(|(id, (path, kind, size))| {
                let name = path.rsplit('/').next().unwrap();
                SearchDocument::new(ItemId::new(id as u64 + 1), path, name, *kind, *size, 1)
            });
        let engine = QueryEngine::build(SnapshotGeneration::new(1), documents.collect());
        let search = |query: &str| {
            let page = evaluate_query(
                &engine,
                &parse_query(query).unwrap(),
                PageRequest::new(0, 10),
                &CancellationToken::new(),
            );
            let page = page.unwrap();
            let paths = page.rows().iter().map(|row| row.path().to_owned());
            paths.collect::<Vec<_>>()
        };
        let work = ["C:/Work/a.txt", "C:/Work/Plans"];
        assert_eq!(search("in:c:\\work"), work);
        assert_eq!(search("in:\"C:/Work/\""), work);
        assert_eq!(search("in:C:/"), ["C:/top.txt"]);
        let mut everything = search("path:c:/");
        everything.retain(|path| path.starts_with("C:/Work/"));
        assert!(everything.len() > work.len());
        assert_eq!(search("within:\"C:/Work\""), everything);
        assert_eq!(search("size:big"), ["C:/Work/Plans", "C:/Work/Plans/b.txt"]);
        assert_eq!(search("size:empty"), ["C:/top.txt"]);
        assert!(search("size:huge").is_empty());
    }
}

#[cfg(test)]
mod folder_partitions {
    use super::*;
    #[test]
    fn compact_rows_preserve_explicit_names_and_extension_matches() {
        let engine = QueryEngine::build(
            SnapshotGeneration::new(1),
            vec![
                SearchDocument::new(
                    ItemId::new(1),
                    "C:/folder/source.txt",
                    "Alias.PDF",
                    ItemKind::File,
                    7,
                    20261222,
                ),
                SearchDocument::new(
                    ItemId::new(2),
                    r"C:\folder\Résumé.PDF",
                    "Résumé.PDF",
                    ItemKind::File,
                    7,
                    20261222,
                ),
            ],
        );
        for (text, expected) in [("alias ext:pdf", 1), ("résumé ext:pdf", 2)] {
            let result = evaluate_query(
                &engine,
                &parse_query(text).unwrap(),
                PageRequest::new(0, 5),
                &CancellationToken::new(),
            )
            .unwrap();
            assert_eq!(result.item_ids(), [ItemId::new(expected)]);
        }
    }

    fn file(root: &str, name: &str) -> SearchDocument {
        SearchDocument::new_with_source(
            ItemId::new(1),
            format!("C:/{root}/{name}"),
            name,
            ItemKind::File,
            7,
            20261222,
            SearchResultSource::folder_root(root),
        )
    }
    fn paths(index: &QueryEngine, offset: usize, limit: usize) -> (Vec<String>, Option<usize>) {
        let page = evaluate_query(
            index,
            &parse_query("ext:txt -hidden").unwrap(),
            PageRequest::new(offset, limit),
            &CancellationToken::new(),
        )
        .unwrap();
        (
            page.rows().iter().map(|r| r.path().to_owned()).collect(),
            page.next_offset(),
        )
    }
    #[test]
    fn interleaved_root_fragments_are_replaced_together_and_empty_noops_keep_generation() {
        let old = QueryEngine::build(
            SnapshotGeneration::new(1),
            vec![
                file("a", "first.txt"),
                file("b", "other.txt"),
                file("a", "last.txt"),
            ],
        );
        let updated = old.replace_folder(
            SnapshotGeneration::new(2),
            "a",
            vec![file("a", "first.txt")],
        );
        assert_eq!(
            paths(&updated, 0, 10).0,
            vec!["C:/a/first.txt", "C:/b/other.txt"]
        );
        let unchanged = updated.replace_folder(SnapshotGeneration::new(3), "offline", Vec::new());
        assert_eq!(unchanged.generation(), updated.generation());
    }
    #[test]
    fn folder_snapshot_roundtrips_queries_and_rejects_mismatched_metadata() {
        let times = FileTimes {
            modified: 7,
            created: 5,
        };
        let engine = QueryEngine::build(
            SnapshotGeneration::new(1),
            vec![
                file("a", "report.txt").with_times(times),
                file("b", "other.txt"),
            ],
        );
        let data = engine
            .encode_folder("a", "config a", &SavedState::default())
            .unwrap();
        let empty = QueryEngine::build(SnapshotGeneration::new(2), Vec::new());
        let load = |bytes: &[u8], config: &str| {
            empty
                .restore_folder(
                    SnapshotGeneration::new(3),
                    "a",
                    std::path::Path::new("C:/a"),
                    config,
                    bytes,
                    1_000_000,
                )
                .map(|(engine, _)| engine)
        };
        let restored = load(&data, "config a").unwrap();
        assert_eq!(
            paths(&restored, 0, 10),
            (vec!["C:/a/report.txt".into()], None)
        );
        assert_eq!(restored.documents().next().unwrap().times, times);
        let query = parse_query("report size:7 modified:2026-12-22").unwrap();
        assert_eq!(
            evaluate_query(
                &restored,
                &query,
                PageRequest::new(0, 20),
                &CancellationToken::new()
            )
            .unwrap()
            .rows()
            .len(),
            1
        );
        assert!(load(&data, "other config").is_none());
        for len in 0..data.len() {
            assert!(load(&data[..len], "config a").is_none());
        }
        let mut bad = data.clone();
        let mid = bad.len() / 2;
        bad[mid] ^= 1;
        assert!(load(&bad, "config a").is_none());
        assert!(
            empty
                .restore_folder(
                    SnapshotGeneration::new(4),
                    "a",
                    std::path::Path::new("C:/other"),
                    "config a",
                    &data,
                    1_000_000
                )
                .is_none()
        );
    }
    #[test]
    fn updating_one_root_keeps_other_indexes_and_existing_readers_intact() {
        let old = QueryEngine::build(
            SnapshotGeneration::new(1),
            vec![
                file("a", "old.txt"),
                file("b", "hidden.txt"),
                file("b", "other.txt"),
            ],
        );
        let updated =
            old.replace_folder(SnapshotGeneration::new(2), "a", vec![file("a", "new.txt")]);
        assert!(std::sync::Arc::ptr_eq(
            &old.partitions[1],
            &updated.partitions[1]
        ));
        assert_eq!(paths(&old, 0, 1), (vec!["C:/a/old.txt".into()], Some(1)));
        assert_eq!(
            paths(&updated, 0, 1),
            (vec!["C:/a/new.txt".into()], Some(1))
        );
        assert_eq!(paths(&updated, 1, 1), (vec!["C:/b/other.txt".into()], None));
        let unchanged =
            updated.replace_folder(SnapshotGeneration::new(3), "a", vec![file("a", "new.txt")]);
        assert!(std::sync::Arc::ptr_eq(
            &updated.partitions[0],
            &unchanged.partitions[0]
        ));
        assert_eq!(unchanged.generation(), updated.generation());
        let forced =
            updated.rebuild_folder(SnapshotGeneration::new(4), "a", vec![file("a", "new.txt")]);
        assert!(!Arc::ptr_eq(&forced.partitions[0], &updated.partitions[0]));
        let removed = updated.replace_folder(SnapshotGeneration::new(4), "a", vec![]);
        assert_eq!(
            paths(&removed, 0, 10),
            (vec!["C:/b/other.txt".into()], None)
        );
    }
}
