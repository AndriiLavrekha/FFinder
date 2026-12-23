//! Query language and search engine boundaries for FFinder.

#![forbid(unsafe_code)]

mod browse;
mod folder_snapshot;
mod overlay;
pub use browse::{SortField, SortOrder};
pub use folder_snapshot::MAX_FOLDER_SNAPSHOT_BYTES;
pub use overlay::{FolderPatch, MAX_OVERLAY_ROWS, PathCheck};

use std::collections::{BTreeSet, HashMap};
use std::ops::Not;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration};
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

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FieldPredicate {
    Extension(String),
    Path(String),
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
    MissingNegatedTerm,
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
        if let Some(quote_start) = attached_field_quote_start(input, cursor) {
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
    ["ext", "path", "type", "size", "modified", "regex"]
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
        "ext" | "path" | "type" | "size" | "modified" | "regex" => Some((field, value)),
        _ => None,
    }
}

fn parse_regex_predicate(
    token: &LexToken,
    raw_value: &str,
) -> Result<QueryPredicate, QueryDiagnostic> {
    BoundedRegexPredicate::parse(unquote_attached_field_value(raw_value).to_owned())
        .map(QueryPredicate::Regex)
        .ok_or_else(|| invalid_field_value(token))
}

fn parse_field(
    token: &LexToken,
    field_name: &str,
    raw_value: &str,
) -> Result<FieldPredicate, QueryDiagnostic> {
    match field_name {
        "ext" => Ok(FieldPredicate::extension(
            unquote_attached_field_value(raw_value).trim_start_matches('.'),
        )),
        "path" => Ok(FieldPredicate::path(unquote_attached_field_value(
            raw_value,
        ))),
        "type" => match raw_value {
            "file" => Ok(FieldPredicate::item_type_file()),
            "folder" | "directory" => Ok(FieldPredicate::item_type_folder()),
            "other" => Ok(FieldPredicate::item_type_other()),
            _ => Err(invalid_field_value(token)),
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

fn parse_size_predicate(raw: &str) -> Option<SizePredicate> {
    if let Some((min, max)) = raw.split_once("..") {
        return Some(SizePredicate::RangeInclusive {
            min: min.parse().ok()?,
            max: max.parse().ok()?,
        });
    }
    let (op, value) = parse_range_operator(raw);
    Some(SizePredicate::Compare {
        op,
        bytes: value.parse().ok()?,
    })
}

fn parse_date_predicate(raw: &str) -> Option<DatePredicate> {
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
    if raw.len() != 10 {
        return None;
    }
    let year = raw[0..4].parse::<u32>().ok()?;
    let month = raw[5..7].parse::<u32>().ok()?;
    let day = raw[8..10].parse::<u32>().ok()?;
    if raw.as_bytes()[4] != b'-' || raw.as_bytes()[7] != b'-' {
        return None;
    }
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

    fn normalized_name(&self) -> &str {
        self.alias
            .as_deref()
            .unwrap_or_else(|| self.normalized_path.rsplit('/').next().unwrap_or_default())
    }

    fn extension(&self) -> &str {
        self.normalized_name()
            .rsplit_once('.')
            .map_or("", |(_, ext)| ext)
    }

    /// Approximate retained row, normalized strings and posting offsets.
    #[must_use]
    pub fn index_cost(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.path.len()
            + self.normalized_path.len() * 5
            + self.alias.as_deref().map_or(0, |name| name.len() * 5)
            + 64
            + 2 * std::mem::size_of::<u32>()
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
    rows: Arc<PartitionRows>,
}

#[derive(Debug)]
struct PartitionRows {
    documents: Vec<SearchDocument>,
    trigram_index: HashMap<String, Vec<u32>>,
    extension_index: HashMap<String, Vec<u32>>,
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

    pub fn documents(&self) -> impl Iterator<Item = &SearchDocument> {
        self.partitions
            .iter()
            .flat_map(|part| part.visible().map(|(_, doc)| doc))
    }

    #[must_use]
    pub fn build(generation: SnapshotGeneration, documents: Vec<SearchDocument>) -> Self {
        if documents.len() <= u32::MAX as usize
            && let Some(first) = documents.first()
            && documents.iter().all(|doc| doc.source == first.source)
        {
            return Self {
                generation,
                partitions: vec![Arc::new(Partition::build(documents))],
            };
        }
        let mut partitions = Vec::new();
        // Keep input order even if callers interleave roots. Posting offsets
        // are local to each run, so a 32-bit offset never truncates an ID.
        let mut run: Vec<SearchDocument> = Vec::new();
        for doc in documents {
            if run.len() == u32::MAX as usize
                || run.last().is_some_and(|last| last.source != doc.source)
            {
                partitions.push(Arc::new(Partition::build(std::mem::take(&mut run))));
            }
            run.push(doc);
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
        Some(
            parts
                .map(|part| part.rows.documents.len() - part.hidden.len())
                .sum(),
        )
    }

    /// Replace or remove a folder while retaining the other roots and
    /// the first position of this folder in the result ordering.
    #[must_use]
    pub fn replace_folder(
        &self,
        generation: SnapshotGeneration,
        id: &str,
        documents: Vec<SearchDocument>,
    ) -> Self {
        let mut matches = self
            .partitions
            .iter()
            .filter(|part| part.folder_id() == Some(id));
        let identical = match matches.next() {
            None => documents.is_empty(),
            Some(part) => {
                !part.provisional
                    && part.hidden.is_empty()
                    && part.rows.documents == documents
                    && matches.next().is_none()
            }
        };
        if identical {
            return self.clone();
        }
        self.rebuild_folder(generation, id, documents)
    }

    #[must_use]
    pub fn rebuild_folder(
        &self,
        generation: SnapshotGeneration,
        id: &str,
        documents: Vec<SearchDocument>,
    ) -> Self {
        let mut partitions = Vec::with_capacity(self.partitions.len() + 1);
        let mut position = None;
        for part in &self.partitions {
            if part.folder_id() == Some(id) {
                position.get_or_insert(partitions.len());
            } else {
                partitions.push(Arc::clone(part));
            }
        }
        if !documents.is_empty() {
            let at = position.unwrap_or(partitions.len());
            partitions.splice(at..at, Self::build(generation, documents).partitions);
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

    fn visible(&self) -> impl Iterator<Item = (u32, &SearchDocument)> {
        self.rows
            .documents
            .iter()
            .enumerate()
            .map(|(row, doc)| (row as u32, doc))
            .filter(|(row, _)| !self.is_hidden(*row))
    }

    fn folder_id(&self) -> Option<&str> {
        match self.rows.documents.first()?.source() {
            SearchResultSource::FolderRoot { id } => Some(id),
            _ => None,
        }
    }

    fn retained_bytes(
        documents: &Vec<SearchDocument>,
        trigrams: &HashMap<String, Vec<u32>>,
        extensions: &HashMap<String, Vec<u32>>,
    ) -> usize {
        let rows = documents.capacity() * std::mem::size_of::<SearchDocument>()
            + documents
                .iter()
                .map(|doc| {
                    doc.path.len()
                        + doc.normalized_path.len()
                        + doc.alias.as_deref().map_or(0, str::len)
                })
                .sum::<usize>();
        let maps = [trigrams, extensions]
            .iter()
            .map(|index| {
                index.capacity() * 80
                    + index
                        .iter()
                        .map(|(key, list)| key.capacity() + list.capacity() * 4)
                        .sum::<usize>()
            })
            .sum::<usize>();
        // Path order plus one sorted order.
        rows + maps + documents.len() * 2 * std::mem::size_of::<u32>()
    }

    fn build(documents: Vec<SearchDocument>) -> Self {
        let mut trigram_index: HashMap<String, Vec<u32>> = HashMap::new();
        let mut extension_index: HashMap<String, Vec<u32>> = HashMap::new();
        for (index, document) in documents.iter().enumerate() {
            let index = index as u32;
            let mut keys = trigrams(&document.normalized_path);
            if let Some(alias) = &document.alias {
                keys.extend(trigrams(alias));
            }
            for trigram in keys {
                trigram_index.entry(trigram).or_default().push(index);
            }
            let extension = document.extension();
            if !extension.is_empty() {
                extension_index
                    .entry(extension.to_owned())
                    .or_default()
                    .push(index);
            }
        }
        for list in trigram_index
            .values_mut()
            .chain(extension_index.values_mut())
        {
            list.shrink_to_fit();
        }
        Self {
            estimated_bytes: Self::retained_bytes(&documents, &trigram_index, &extension_index),
            provisional: false,
            files: Self::file_order(&documents),
            hidden: Vec::new(),
            sorted: Mutex::default(),
            rows: Arc::new(PartitionRows {
                documents,
                trigram_index,
                extension_index,
            }),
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

    /// Without an order, searches use index order and browsing uses paths.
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

pub fn evaluate_query_with_metrics(
    engine: &QueryEngine,
    query: &ParsedQuery,
    page: PageRequest,
    cancellation: &CancellationToken,
) -> Result<(SearchResultPage, QueryEvaluationMetrics), QueryEvaluationError> {
    let mut metrics = QueryEvaluationMetrics::default();
    cancellation.check()?;
    let mut rows = Vec::new();
    let mut sortable = Vec::new();
    let mut matched = 0usize;
    let mut regex_cache = HashMap::new();
    let end = page.offset.saturating_add(page.limit);
    let predicates: Vec<_> = query.predicates().iter().map(normalize_predicate).collect();
    'partitions: for partition in &engine.partitions {
        // Borrow sorted posting lists. Unindexed predicates use a range over
        // the corpus and never allocate a set of every document ID.
        let mut lists: Vec<&[u32]> = Vec::new();
        for predicate in &predicates {
            cancellation.check()?;
            match predicate {
                QueryPredicate::Literal(value)
                | QueryPredicate::Phrase(value)
                | QueryPredicate::Field(FieldPredicate::Path(value)) => {
                    for trigram in trigrams(value) {
                        lists.push(
                            partition
                                .rows
                                .trigram_index
                                .get(&trigram)
                                .map_or(&[], Vec::as_slice),
                        );
                    }
                }
                QueryPredicate::Field(FieldPredicate::Extension(value)) => {
                    lists.push(
                        partition
                            .rows
                            .extension_index
                            .get(value)
                            .map_or(&[], Vec::as_slice),
                    );
                }
                _ => {}
            }
        }
        lists.retain(|list| list.len() != partition.rows.documents.len());
        lists.sort_unstable_by_key(|list| list.len());
        let count = lists
            .first()
            .map_or(partition.rows.documents.len(), |list| list.len());
        for position in 0..count {
            cancellation.check()?;
            let index = lists.first().map_or(position as u32, |list| list[position]);
            if lists
                .iter()
                .skip(1)
                .any(|list| list.binary_search(&index).is_err())
            {
                continue;
            }
            if partition.is_hidden(index) {
                continue;
            }
            metrics.evaluated_documents += 1;
            let document = &partition.rows.documents[index as usize];
            if !predicates
                .iter()
                .all(|predicate| predicate_matches(predicate, document, &mut regex_cache))
            {
                continue;
            }
            if page.sort.is_some() {
                // The first row can be anywhere, so every match is needed.
                sortable.push((matched, document));
                matched += 1;
                continue;
            }
            if matched >= page.offset && rows.len() < page.limit {
                rows.push(document.result_row());
            }
            matched += 1;
            // One match past the page is enough to know a next page exists.
            if matched > end {
                break 'partitions;
            }
        }
    }
    if let Some(sort) = page.sort {
        cancellation.check()?;
        // The match position separates otherwise equal rows, so pages never
        // repeat or skip one.
        let order = |a: &(usize, &SearchDocument), b: &(usize, &SearchDocument)| {
            a.1.compare(b.1, sort).then(a.0.cmp(&b.0))
        };
        if end < sortable.len() {
            sortable.select_nth_unstable_by(end, order);
            sortable.truncate(end);
        }
        sortable.sort_unstable_by(order);
        rows.extend(
            sortable
                .iter()
                .skip(page.offset)
                .map(|(_, document)| document.result_row()),
        );
    }
    let next_offset = (end < matched).then_some(end);
    Ok((
        SearchResultPage::new(engine.generation, rows, next_offset),
        metrics,
    ))
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct QueryEvaluationMetrics {
    pub evaluated_documents: usize,
}

/// Normalizes predicate text once per query, as `predicate_matches` expects.
fn normalize_predicate(predicate: &QueryPredicate) -> QueryPredicate {
    match predicate {
        QueryPredicate::Literal(value) => QueryPredicate::Literal(normalize_path(value)),
        QueryPredicate::Phrase(value) => QueryPredicate::Phrase(normalize_path(value)),
        QueryPredicate::Field(FieldPredicate::Path(value)) => {
            QueryPredicate::Field(FieldPredicate::Path(normalize_path(value)))
        }
        QueryPredicate::Field(FieldPredicate::Extension(value)) => QueryPredicate::Field(
            FieldPredicate::Extension(normalize_text(value.trim_start_matches('.'))),
        ),
        QueryPredicate::Not(inner) => QueryPredicate::Not(Box::new(normalize_predicate(inner))),
        other => other.clone(),
    }
}

fn predicate_matches(
    predicate: &QueryPredicate,
    document: &SearchDocument,
    regex_cache: &mut HashMap<String, Regex>,
) -> bool {
    match predicate {
        QueryPredicate::Literal(value) | QueryPredicate::Phrase(value) => {
            document.normalized_name().contains(value) || document.normalized_path.contains(value)
        }
        QueryPredicate::Regex(value) => regex_predicate_matches(value, document, regex_cache),
        QueryPredicate::Field(FieldPredicate::Extension(value)) => document.extension() == value,
        QueryPredicate::Field(FieldPredicate::Path(value)) => {
            document.normalized_path.contains(value)
        }
        QueryPredicate::Field(FieldPredicate::Type(kind)) => match kind {
            ItemTypePredicate::File => document.kind == ItemKind::File,
            ItemTypePredicate::Folder => document.kind == ItemKind::Directory,
            ItemTypePredicate::Other => document.kind == ItemKind::Other,
        },
        QueryPredicate::Field(FieldPredicate::Size(size)) => size.matches(document.size_bytes),
        QueryPredicate::Field(FieldPredicate::Modified(modified)) => {
            modified.matches(document.modified_yyyymmdd)
        }
        QueryPredicate::Not(inner) => !predicate_matches(inner, document, regex_cache),
    }
}

fn regex_predicate_matches(
    predicate: &BoundedRegexPredicate,
    document: &SearchDocument,
    regex_cache: &mut HashMap<String, Regex>,
) -> bool {
    if !regex_cache.contains_key(predicate.pattern()) {
        let Ok(regex) = RegexBuilder::new(predicate.pattern())
            .case_insensitive(true)
            .build()
        else {
            return false;
        };
        regex_cache.insert(predicate.pattern().to_owned(), regex);
    }

    let regex = regex_cache
        .get(predicate.pattern())
        .expect("regex cache entry must exist after insertion");
    regex.is_match(document.normalized_name()) || regex.is_match(&document.normalized_path)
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

fn trigrams(value: &str) -> BTreeSet<String> {
    let chars = value.chars().collect::<Vec<_>>();
    if chars.len() < 3 {
        return BTreeSet::new();
    }
    chars
        .windows(3)
        .map(|window| window.iter().collect::<String>())
        .collect()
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
        let data = engine.encode_folder("a", "config a").unwrap();
        let empty = QueryEngine::build(SnapshotGeneration::new(2), Vec::new());
        let load = |bytes: &[u8], config: &str| {
            empty.restore_folder(
                SnapshotGeneration::new(3),
                "a",
                std::path::Path::new("C:/a"),
                config,
                bytes,
                1_000_000,
            )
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
