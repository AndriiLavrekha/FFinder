//! Compact, immutable rows of one source.
//!
//! Every distinct name is stored once and folders form a tree, so a row needs
//! no path of its own. Rows are kept in path order.
use super::*;
use std::borrow::Cow;
use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::hash::{BuildHasher, RandomState};

const NONE: u32 = u32::MAX;
/// Name offsets have 32 bits. One more path always fits below this limit.
const MAX_NAME_BYTES: usize = 3 << 30;

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Names {
    /// Lower case names, back to back.
    folded: String,
    ends: Vec<u32>,
    /// Position in `original_ends`, or `NONE` for a name in lower case.
    originals: Vec<u32>,
    original: String,
    original_ends: Vec<u32>,
}

fn slice<'a>(text: &'a str, ends: &[u32], at: usize) -> &'a str {
    let start = at.checked_sub(1).map_or(0, |before| ends[before] as usize);
    &text[start..ends[at] as usize]
}

impl Names {
    pub(super) fn len(&self) -> usize {
        self.ends.len()
    }

    pub(super) fn folded(&self, name: u32) -> &str {
        slice(&self.folded, &self.ends, name as usize)
    }

    pub(super) fn original(&self, name: u32) -> &str {
        match self.originals[name as usize] {
            NONE => self.folded(name),
            at => slice(&self.original, &self.original_ends, at as usize),
        }
    }

    pub(super) fn push(&mut self, text: &str) -> u32 {
        let folded = normalize_path(text);
        self.originals.push(if folded == text {
            NONE
        } else {
            self.original.push_str(text);
            self.original_ends.push(self.original.len() as u32);
            self.original_ends.len() as u32 - 1
        });
        self.folded.push_str(&folded);
        self.ends.push(self.folded.len() as u32);
        self.ends.len() as u32 - 1
    }

    fn bytes(&self) -> usize {
        self.folded.len()
            + self.original.len()
            + 4 * (self.ends.len() + self.originals.len() + self.original_ends.len())
    }

    /// Marks the names that contain `text`, which is already in lower case.
    pub(super) fn containing(&self, text: &str) -> Vec<bool> {
        let mut found = vec![text.is_empty(); self.len()];
        if text.is_empty() {
            return found;
        }
        // One pass over all names. A match across two names does not count.
        let finder = memchr::memmem::Finder::new(text);
        let bytes = self.folded.as_bytes();
        let (mut at, mut name) = (0, 0);
        while let Some(offset) = finder.find(&bytes[at..]) {
            let start = at + offset;
            // Common terms hit consecutive names. Avoid a binary search
            // over the entire remaining dictionary for every one of them.
            if self.ends[name] as usize <= start {
                name += 1;
                if self.ends[name] as usize <= start {
                    name += self.ends[name..].partition_point(|end| *end as usize <= start);
                }
            }
            let end = self.ends[name] as usize;
            if start + text.len() <= end {
                found[name] = true;
                at = end;
            } else {
                at = start + 1;
            }
        }
        found
    }

    pub(super) fn matching(&self, test: impl Fn(&str) -> bool) -> Vec<bool> {
        (0..self.len() as u32)
            .map(|name| test(self.folded(name)))
            .collect()
    }

    /// Position of every name in lower case order. Equal names share one.
    pub(super) fn ranks(&self) -> Vec<u32> {
        // Most names differ in their first bytes, which avoids reading them.
        let mut order: Vec<_> = (0..self.len() as u32)
            .map(|name| {
                let text = self.folded(name).as_bytes();
                let mut start = [0; 8];
                let length = text.len().min(8);
                start[..length].copy_from_slice(&text[..length]);
                (u64::from_be_bytes(start), name)
            })
            .collect();
        order.sort_unstable_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| self.folded(a.1).cmp(self.folded(b.1)))
        });
        let mut ranks = vec![0; self.len()];
        let mut rank = 0;
        for (at, (_, name)) in order.iter().enumerate() {
            if at > 0 && self.folded(order[at - 1].1) != self.folded(*name) {
                rank += 1;
            }
            ranks[*name as usize] = rank;
        }
        ranks
    }

    fn shrink(&mut self) {
        self.folded.shrink_to_fit();
        self.ends.shrink_to_fit();
        self.originals.shrink_to_fit();
        self.original.shrink_to_fit();
        self.original_ends.shrink_to_fit();
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Rows {
    pub(super) names: Names,
    /// Folder 0 is empty and holds paths without a folder. Every other folder
    /// comes after its parent. Its name ends with the path separator.
    pub(super) folder_parents: Vec<u32>,
    pub(super) folder_names: Vec<u32>,
    pub(super) folders: Vec<u32>,
    pub(super) row_names: Vec<u32>,
    pub(super) kinds: Vec<ItemKind>,
    pub(super) sizes: Vec<u64>,
    /// The local day, for `modified:` filters.
    pub(super) days: Vec<u32>,
    pub(super) modified: Vec<u32>,
    pub(super) created: Vec<u32>,
    /// Empty while every ID is the row number plus one.
    pub(super) ids: Vec<u64>,
    /// Names that differ from the end of the path. Never used for folders.
    pub(super) aliases: BTreeMap<u32, u32>,
    pub(super) source: Arc<SearchResultSource>,
}

impl Rows {
    fn new(source: Arc<SearchResultSource>) -> Self {
        let mut names = Names::default();
        let empty = names.push("");
        Self {
            names,
            folder_parents: vec![0],
            folder_names: vec![empty],
            folders: Vec::new(),
            row_names: Vec::new(),
            kinds: Vec::new(),
            sizes: Vec::new(),
            days: Vec::new(),
            modified: Vec::new(),
            created: Vec::new(),
            ids: Vec::new(),
            aliases: BTreeMap::new(),
            source,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.folders.len()
    }

    /// Includes the path order, one sorted order and the folder sizes of the
    /// partition.
    pub(super) fn bytes(&self) -> usize {
        self.names.bytes()
            + (8 + 16) * self.folder_parents.len()
            + (29 + 8) * self.len()
            + 8 * self.ids.len()
            + 64 * self.aliases.len()
            + refinement::reserved_bytes(self.len())
    }

    pub(super) fn id(&self, row: u32) -> ItemId {
        ItemId::new(match self.ids.get(row as usize) {
            Some(id) => *id,
            None => u64::from(row) + 1,
        })
    }

    pub(super) fn last_id(&self) -> u64 {
        self.ids.iter().copied().max().unwrap_or(self.len() as u64)
    }

    pub(super) fn times(&self, row: u32) -> FileTimes {
        FileTimes {
            modified: self.modified[row as usize],
            created: self.created[row as usize],
        }
    }

    /// The name used for sorting, `ext:` and name searches.
    pub(super) fn display_name(&self, row: u32) -> u32 {
        match self.aliases.is_empty() {
            true => self.row_names[row as usize],
            false => *self
                .aliases
                .get(&row)
                .unwrap_or(&self.row_names[row as usize]),
        }
    }

    /// Name parts of a folder, the outermost first.
    fn folder_parts(&self, mut folder: u32) -> Vec<u32> {
        let mut parts = Vec::with_capacity(16);
        while folder != 0 {
            parts.push(self.folder_names[folder as usize]);
            folder = self.folder_parents[folder as usize];
        }
        parts.reverse();
        parts
    }

    pub(super) fn folder_path(&self, folder: u32) -> String {
        let parts = self.folder_parts(folder);
        parts
            .iter()
            .map(|part| self.names.original(*part))
            .collect()
    }

    pub(super) fn path(&self, row: u32) -> String {
        let mut path = self.folder_path(self.folders[row as usize]);
        path.push_str(self.names.original(self.row_names[row as usize]));
        path
    }

    pub(super) fn folded_path(&self, row: u32, path: &mut String) {
        path.clear();
        for part in self.folder_parts(self.folders[row as usize]) {
            path.push_str(self.names.folded(part));
        }
        path.push_str(self.names.folded(self.row_names[row as usize]));
    }

    /// Compares the lower case paths, then the original ones.
    pub(super) fn compare_paths(&self, a: u32, other: &Self, b: u32) -> Ordering {
        let (a_name, b_name) = (self.row_names[a as usize], other.row_names[b as usize]);
        let (a, b) = (self.folders[a as usize], other.folders[b as usize]);
        if std::ptr::eq(self, other) && a == b {
            return if a_name == b_name {
                Ordering::Equal
            } else {
                let names = &self.names;
                (names.folded(a_name), names.original(a_name))
                    .cmp(&(names.folded(b_name), names.original(b_name)))
            };
        }
        let (mut a, mut b) = (self.folder_parts(a), other.folder_parts(b));
        a.push(a_name);
        b.push(b_name);
        let folded = a.iter().map(|part| self.names.folded(*part));
        folded
            .cmp(b.iter().map(|part| other.names.folded(*part)))
            .then_with(|| {
                let original = a.iter().map(|part| self.names.original(*part));
                original.cmp(b.iter().map(|part| other.names.original(*part)))
            })
    }

    pub(super) fn document(&self, row: u32) -> SearchDocument {
        let at = row as usize;
        SearchDocument::new_with_source(
            self.id(row),
            self.path(row),
            self.names.original(self.display_name(row)),
            self.kinds[at],
            self.sizes[at],
            self.days[at],
            Arc::clone(&self.source),
        )
        .with_times(self.times(row))
    }

    pub(super) fn result_row(&self, row: u32) -> SearchResultRow {
        let at = row as usize;
        SearchResultRow::new_with_source(self.id(row), self.path(row), (*self.source).clone())
            .with_metadata(self.kinds[at], self.sizes[at], self.days[at])
            .with_times(self.times(row))
    }

    /// Whether the lower case path of a folder ends with `text`.
    fn folder_ends_with(&self, mut folder: u32, text: &str) -> bool {
        let mut rest = text.as_bytes();
        loop {
            let name = self.names.folded(self.folder_names[folder as usize]);
            if rest.len() <= name.len() {
                return name.as_bytes().ends_with(rest);
            }
            let Some(before) = rest.strip_suffix(name.as_bytes()) else {
                return false;
            };
            if folder == 0 {
                return false;
            }
            rest = before;
            folder = self.folder_parents[folder as usize];
        }
    }

    /// The folder with this lower case path, which ends with a separator.
    pub(super) fn folder(&self, path: &str) -> Option<u32> {
        (1..self.folder_parents.len() as u32).find(|folder| {
            self.folder_ends_with(*folder, path) && {
                let parts = self.folder_parts(*folder);
                let length: usize = parts
                    .iter()
                    .map(|name| self.names.folded(*name).len())
                    .sum();
                length == path.len()
            }
        })
    }

    /// For every folder, whether it is the one with this path or inside it.
    pub(super) fn folders_within(&self, path: &str) -> Vec<bool> {
        let mut inside = vec![false; self.folder_parents.len()];
        if let Some(top) = self.folder(path) {
            inside[top as usize] = true;
            // Folders come after their parents.
            for folder in top as usize + 1..inside.len() {
                inside[folder] = inside[self.folder_parents[folder] as usize];
            }
        }
        inside
    }

    /// The row with this path in any case. Rows are in path order.
    pub(super) fn find(&self, path: &str) -> Option<u32> {
        let path = normalize_path(path);
        let (mut low, mut high) = (0, self.len() as u32);
        while low < high {
            let row = low + (high - low) / 2;
            let mut parts = self.folder_parts(self.folders[row as usize]);
            parts.push(self.row_names[row as usize]);
            let parts = parts.iter().map(|name| self.names.folded(*name));
            match parts.cmp(path.split_inclusive('/')) {
                Ordering::Equal => return Some(row),
                Ordering::Less => low = row + 1,
                Ordering::Greater => high = row,
            }
        }
        None
    }

    /// Moves rows into the given order.
    fn pick(&mut self, order: &[u32]) {
        fn moved<T: Copy>(column: &mut Vec<T>, order: &[u32]) {
            *column = order.iter().map(|row| column[*row as usize]).collect();
        }
        let ids: Vec<_> = order.iter().map(|row| self.id(*row).get()).collect();
        self.ids = ids;
        moved(&mut self.folders, order);
        moved(&mut self.row_names, order);
        moved(&mut self.kinds, order);
        moved(&mut self.sizes, order);
        moved(&mut self.days, order);
        moved(&mut self.modified, order);
        moved(&mut self.created, order);
        if !self.aliases.is_empty() {
            self.aliases = order
                .iter()
                .enumerate()
                .filter_map(|(to, from)| Some((to as u32, *self.aliases.get(from)?)))
                .collect();
        }
    }
}

/// Which rows contain a text in their path. Folders and names are checked
/// once, so a row only needs two lookups.
pub(super) struct TextMatch {
    names: Vec<bool>,
    /// The match lies in the path of the folder itself.
    folders: Vec<bool>,
    /// For a text with a separator: folders after which `names` may complete it.
    before: Option<Vec<bool>>,
    aliases: bool,
}

impl TextMatch {
    pub(super) fn new(rows: &Rows, text: &str, aliases: bool) -> Self {
        let count = rows.folder_parents.len();
        let mut folders = vec![false; count];
        let Some(split) = text.rfind('/') else {
            let names = rows.names.containing(text);
            for folder in 0..count {
                folders[folder] = names[rows.folder_names[folder] as usize]
                    || folders[rows.folder_parents[folder] as usize];
            }
            return Self {
                names,
                folders,
                before: None,
                aliases,
            };
        };
        let (head, last) = text.split_at(split + 1);
        let names = match last {
            "" => vec![false; rows.names.len()],
            _ => rows.names.matching(|name| name.starts_with(last)),
        };
        let before: Vec<_> = (0..count as u32)
            .map(|folder| rows.folder_ends_with(folder, head))
            .collect();
        for folder in 1..count {
            let parent = rows.folder_parents[folder] as usize;
            folders[folder] = folders[parent]
                || (last.is_empty() && before[folder])
                || (before[parent] && names[rows.folder_names[folder] as usize]);
        }
        Self {
            names,
            folders,
            before: Some(before),
            aliases,
        }
    }

    pub(super) fn matches(&self, rows: &Rows, row: u32) -> bool {
        let folder = rows.folders[row as usize] as usize;
        self.folders[folder]
            || (self.names[rows.row_names[row as usize] as usize]
                && self.before.as_ref().is_none_or(|before| before[folder]))
            || (self.aliases
                && self.before.is_none()
                && self.names[rows.display_name(row) as usize])
    }
}

/// Collects the rows of one folder without keeping their full paths.
#[derive(Clone, Debug)]
pub struct FolderRows {
    pub(super) rows: Rows,
    /// Open addressing over `rows.names`.
    slots: Vec<u32>,
    hasher: RandomState,
    folder_ids: HashMap<(u32, u32), u32>,
    last_folder: (String, u32),
}

impl Default for FolderRows {
    fn default() -> Self {
        Self::from_rows(Rows::new(Arc::new(SearchResultSource::Unknown)))
    }
}

impl PartialEq for FolderRows {
    fn eq(&self, other: &Self) -> bool {
        self.rows == other.rows
    }
}
impl Eq for FolderRows {}

impl From<Vec<SearchDocument>> for FolderRows {
    fn from(documents: Vec<SearchDocument>) -> Self {
        let mut rows = Self::default();
        for document in &documents {
            rows.push(document);
        }
        rows
    }
}

impl FolderRows {
    /// Continues with existing rows.
    pub(super) fn from_rows(rows: Rows) -> Self {
        let folder_ids = (1..rows.folder_parents.len())
            .map(|at| ((rows.folder_parents[at], rows.folder_names[at]), at as u32))
            .collect();
        let mut result = Self {
            rows,
            slots: Vec::new(),
            hasher: RandomState::new(),
            folder_ids,
            last_folder: (String::new(), 0),
        };
        result.grow();
        result
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Memory that the finished index needs for these rows.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.rows.bytes()
    }

    pub fn documents(&self) -> impl Iterator<Item = SearchDocument> + '_ {
        (0..self.len() as u32).map(|row| self.rows.document(row))
    }

    pub(super) fn is_full(&self) -> bool {
        let names = &self.rows.names;
        self.len() >= NONE as usize - 1
            || names.folded.len().max(names.original.len()) >= MAX_NAME_BYTES
    }

    fn grow(&mut self) {
        let size = (self.rows.names.len() * 4).next_power_of_two().max(64);
        self.slots = vec![NONE; size];
        for name in 0..self.rows.names.len() as u32 {
            let slot = self.slot(self.rows.names.original(name));
            // Restored tables may hold a name twice. The first one is enough.
            if self.slots[slot] == NONE {
                self.slots[slot] = name;
            }
        }
    }

    /// The slot that holds `text`, or the free one where it belongs.
    fn slot(&self, text: &str) -> usize {
        let mask = self.slots.len() - 1;
        let mut at = self.hasher.hash_one(text) as usize & mask;
        while self.slots[at] != NONE && self.rows.names.original(self.slots[at]) != text {
            at = (at + 1) & mask;
        }
        at
    }

    pub(super) fn name(&mut self, text: &str) -> u32 {
        let slot = self.slot(text);
        if self.slots[slot] != NONE {
            return self.slots[slot];
        }
        let name = self.rows.names.push(text);
        self.slots[slot] = name;
        if self.rows.names.len() * 2 > self.slots.len() {
            self.grow();
        }
        name
    }

    fn folder(&mut self, path: &str) -> u32 {
        if self.last_folder.0 == path {
            return self.last_folder.1;
        }
        let mut folder = 0;
        for part in path.split_inclusive(['/', '\\']) {
            let name = self.name(part);
            let rows = &mut self.rows;
            folder = *self.folder_ids.entry((folder, name)).or_insert_with(|| {
                rows.folder_parents.push(folder);
                rows.folder_names.push(name);
                rows.folder_parents.len() as u32 - 1
            });
        }
        self.last_folder = (path.to_owned(), folder);
        folder
    }

    /// All rows must have the same source.
    pub fn push(&mut self, document: &SearchDocument) {
        if self.is_empty() {
            self.rows.source = Arc::clone(&document.source);
        }
        let row = self.len() as u32;
        let start = document.path.rfind(['/', '\\']).map_or(0, |at| at + 1);
        let (folder, name) = document.path.split_at(start);
        let folder = self.folder(folder);
        let name = self.name(name);
        if let Some(alias) = &document.alias {
            let alias = self.name(alias);
            self.rows.aliases.insert(row, alias);
        }
        let rows = &mut self.rows;
        let id = document.item_id.get();
        if rows.ids.is_empty() && id != u64::from(row) + 1 {
            rows.ids = (1..=u64::from(row)).collect();
        }
        if !rows.ids.is_empty() || id != u64::from(row) + 1 {
            rows.ids.push(id);
        }
        rows.folders.push(folder);
        rows.row_names.push(name);
        rows.kinds.push(document.kind);
        rows.sizes.push(document.size_bytes);
        rows.days.push(document.modified_yyyymmdd);
        rows.modified.push(document.times.modified);
        rows.created.push(document.times.created);
    }

    /// Keeps rows for which `keep` is true.
    pub(super) fn retain(&mut self, keep: impl Fn(u32) -> bool) {
        let order: Vec<_> = (0..self.len() as u32).filter(|row| keep(*row)).collect();
        self.rows.pick(&order);
    }

    /// Puts the rows into path order. Scans already deliver them that way.
    pub(super) fn finish(self) -> Rows {
        let mut rows = self.rows;
        let count = rows.len() as u32;
        if (1..count).any(|row| rows.compare_paths(row - 1, &rows, row).is_gt()) {
            let mut order: Vec<_> = (0..count).collect();
            order.sort_by(|a, b| rows.compare_paths(*a, &rows, *b));
            rows.pick(&order);
        }
        if (0..).zip(&rows.ids).all(|(row, id)| *id == row + 1) {
            rows.ids = Vec::new();
        }
        rows.names.shrink();
        rows.folder_parents.shrink_to_fit();
        rows.folder_names.shrink_to_fit();
        rows.folders.shrink_to_fit();
        rows.row_names.shrink_to_fit();
        rows.kinds.shrink_to_fit();
        rows.sizes.shrink_to_fit();
        rows.days.shrink_to_fit();
        rows.modified.shrink_to_fit();
        rows.created.shrink_to_fit();
        rows.ids.shrink_to_fit();
        rows
    }
}

/// The key that sorts the entries of one folder like the index does. Pass
/// `contents` for the place of everything inside a folder.
#[must_use]
pub fn entry_order(name: &str, contents: bool) -> (String, Cow<'_, str>) {
    let mut folded = normalize_path(name);
    if !contents {
        return (folded, name.into());
    }
    folded.push('/');
    (folded, format!("{name}/").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every path is matched exactly as a search in the full text would.
    #[test]
    fn text_matches_equal_a_search_in_the_full_path() {
        let paths = [
            "C:/work/Archive/report.txt",
            "C:/work/archive",
            "C:/work/archive-old/a.b",
            "C:\\work\\Résumé\\İx.PDF",
            "C:/work/ab/abab/ab",
            "//server/share/ab/file",
            "loose.txt",
            "C:/work/ab",
        ];
        let documents: Vec<_> = (1..)
            .zip(paths)
            .map(|(id, path)| {
                let name = path.rsplit(['/', '\\']).next().unwrap();
                SearchDocument::new(ItemId::new(id), path, name, ItemKind::File, id, 0)
            })
            .collect();
        let rows = FolderRows::from(documents.clone()).finish();
        let mut stored: Vec<_> = (0..rows.len() as u32).map(|r| rows.document(r)).collect();
        assert!(stored.is_sorted_by(|a, b| a.path_order() <= b.path_order()));
        stored.sort_by_key(|doc| doc.item_id);
        assert_eq!(stored, documents);

        let mut texts = vec![String::new(), "zz".into(), "/ab/x".into(), "b/a/".into()];
        for path in paths {
            let chars: Vec<_> = normalize_path(path).chars().collect();
            for start in 0..chars.len() {
                for end in start + 1..=chars.len() {
                    texts.push(chars[start..end].iter().collect());
                }
            }
        }
        let mut folded = String::new();
        for text in texts {
            let found = TextMatch::new(&rows, &text, true);
            for row in 0..rows.len() as u32 {
                rows.folded_path(row, &mut folded);
                let expected = folded.contains(&text);
                assert_eq!(found.matches(&rows, row), expected, "{text:?} in {folded}");
            }
        }
    }

    #[test]
    fn many_names_stay_distinct_and_equal_names_are_stored_once() {
        let mut rows = FolderRows::default();
        for i in 0..5_000 {
            for name in [format!("N{i}"), "index.js".into()] {
                let path = format!("C:/d{i}/{name}");
                let id = ItemId::new(rows.len() as u64 + 1);
                rows.push(&SearchDocument::new(id, path, name, ItemKind::File, 1, 0));
            }
        }
        // Empty name, drive, folders, files and the shared name.
        assert_eq!(rows.rows.names.len(), 2 + 5_000 + 5_000 + 1);
        let last = rows.documents().last().unwrap();
        assert_eq!(last.path(), "C:/d4999/index.js");
    }
}
