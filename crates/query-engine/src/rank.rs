//! Orders matches by how well they fit the words of a query.
use super::*;

/// Added for folders that programs fill, so that their files come after
/// similar names in the folders of the user.
const PROGRAM_FOLDER: u8 = 5;

/// The first score of names that lack some of the words.
const IN_FOLDER: u8 = 8;

/// The words a name can contain.
pub(super) struct Ranking {
    words: Vec<String>,
    /// All words as typed, to find a name that is exactly the query.
    whole: String,
}

impl Ranking {
    /// Expects normalized predicates.
    pub(super) fn new(predicates: &[QueryPredicate]) -> Self {
        let words: Vec<_> = predicates
            .iter()
            .filter_map(|predicate| match predicate {
                QueryPredicate::Literal(text) | QueryPredicate::Phrase(text) => {
                    // In `folder/name` only the last part can be in a name.
                    Some(text.rsplit('/').next().unwrap_or(text).to_owned())
                }
                _ => None,
            })
            .filter(|word| !word.is_empty())
            .collect();
        Self {
            whole: words.join(" "),
            words,
        }
    }

    /// Lower is better. Even numbers leave room for `PROGRAM_FOLDER`.
    fn name(&self, name: &str) -> u8 {
        if self.words.is_empty() {
            return 0;
        }
        if let Some(suffix) = name.strip_prefix(&self.whole) {
            if suffix.is_empty()
                || suffix
                    .strip_prefix('.')
                    .is_some_and(|ext| !ext.contains('.'))
            {
                return 0;
            }
            if self.words.len() == 1 {
                return 2;
            }
        }
        // Check presence and word boundaries together. Many names begin
        // with the first word, which needs no substring search.
        let mut found = 0;
        let mut boundaries = true;
        for word in &self.words {
            if name.starts_with(word) {
                found += 1;
            } else if let Some(boundary) = word_boundary(name, word) {
                found += 1;
                boundaries &= boundary;
            }
        }
        if found < self.words.len() {
            // The rest is in the folder.
            return if found > 0 { IN_FOLDER } else { 10 };
        }
        if !boundaries {
            return 6;
        }
        if name.starts_with(&self.words[0]) {
            2
        } else {
            4
        }
    }

    /// Files in `preferred` come first, in that order, if their name matches.
    pub(super) fn scores<'a>(&'a self, rows: &'a Rows, preferred: &[String]) -> Scores<'a> {
        let preferred = preferred.iter().enumerate();
        Scores {
            preferred: preferred
                .filter_map(|(at, path)| Some((rows.find(path)?, at as u64)))
                .collect(),
            ranking: self,
            rows,
            names: vec![UNKNOWN; rows.names.len()],
            folders: program_folders(rows),
        }
    }
}

/// None for a missing word, otherwise whether it starts at a boundary.
fn word_boundary(name: &str, word: &str) -> Option<bool> {
    let mut found = None;
    for (at, _) in name.match_indices(word) {
        if !name[..at]
            .chars()
            .next_back()
            .is_some_and(char::is_alphanumeric)
        {
            return Some(true);
        }
        found = Some(false);
    }
    found
}

/// Marks folders that hold system files, caches and downloaded code.
fn program_folders(rows: &Rows) -> Vec<bool> {
    let mut marked = vec![false; rows.folder_parents.len()];
    for folder in 1..marked.len() {
        let name = rows.names.folded(rows.folder_names[folder]);
        let parent = rows.folder_parents[folder] as usize;
        let on_drive = parent != 0 && rows.folder_parents[parent] == 0;
        marked[folder] = match name {
            // Shortcuts to installed programs.
            "start menu/" => false,
            "appdata/" | "node_modules/" | "$recycle.bin/" | "__pycache__/" => true,
            "windows/" | "programdata/" if on_drive => true,
            _ => marked[parent] || name.starts_with('.'),
        };
    }
    marked
}

const UNKNOWN: u8 = u8::MAX;

/// Scores for the rows of one partition. Each name is checked once.
pub(super) struct Scores<'a> {
    ranking: &'a Ranking,
    rows: &'a Rows,
    names: Vec<u8>,
    folders: Vec<bool>,
    preferred: HashMap<u32, u64>,
}

impl Scores<'_> {
    /// Lower is better. Of equally good names, the newest comes first.
    pub(super) fn of(&mut self, row: u32) -> u64 {
        let name = self.rows.display_name(row);
        let score = &mut self.names[name as usize];
        if *score == UNKNOWN {
            *score = self.ranking.name(self.rows.names.folded(name));
        }
        let mut score = *score;
        if score < IN_FOLDER
            && let Some(at) = self.preferred.get(&row)
        {
            return *at;
        }
        if self.folders[self.rows.folders[row as usize] as usize] {
            score += PROGRAM_FOLDER;
        }
        (u64::from(score) + 1) << 32 | u64::from(!self.rows.modified[row as usize])
    }
}

/// Keeps only the rows that can still reach the page, because a short word
/// can match millions.
pub(super) struct Best {
    rows: Vec<(u64, (u32, u32))>,
    end: usize,
    full: usize,
    worst_first: bool,
    /// The last key that was good enough when rows were dropped.
    limit: Option<u64>,
}

impl Best {
    pub(super) fn new(end: usize, worst_first: bool) -> Self {
        Self {
            rows: Vec::new(),
            end,
            full: end.max(2048).saturating_mul(2),
            worst_first,
            limit: None,
        }
    }

    pub(super) fn add(&mut self, key: u64, row: (u32, u32)) {
        let key = if self.worst_first { !key } else { key };
        // Input is in (partition, row) order, so a later tie cannot win.
        if self.limit.is_some_and(|limit| key >= limit) {
            return;
        }
        self.rows.push((key, row));
        if self.rows.len() >= self.full {
            self.drop_extra();
        }
    }

    fn drop_extra(&mut self) {
        if (1..self.rows.len()).contains(&self.end) {
            // The position separates equal keys, so pages never repeat a row.
            self.rows.select_nth_unstable(self.end - 1);
            self.rows.truncate(self.end);
            self.limit = Some(self.rows[self.end - 1].0);
        }
    }

    pub(super) fn finish(mut self, offset: usize) -> Vec<(u32, u32)> {
        self.drop_extra();
        self.rows.truncate(self.end);
        if offset >= self.rows.len() {
            return Vec::new();
        }
        if offset > 0 {
            self.rows.select_nth_unstable(offset);
        }
        self.rows[offset..].sort_unstable();
        self.rows.into_iter().skip(offset).map(|r| r.1).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine(files: &[(&str, u32)]) -> QueryEngine {
        let documents = files
            .iter()
            .enumerate()
            .map(|(id, (path, modified))| {
                let name = path.rsplit('/').next().unwrap();
                let kind = ItemKind::File;
                SearchDocument::new(ItemId::new(id as u64 + 1), path, name, kind, 1, 20260101)
                    .with_times(FileTimes {
                        modified: *modified,
                        created: 1,
                    })
            })
            .collect();
        QueryEngine::build(SnapshotGeneration::new(1), documents)
    }

    fn page(engine: &QueryEngine, query: &str, offset: usize, limit: usize) -> SearchResultPage {
        let sort = SortOrder {
            field: SortField::Relevance,
            descending: false,
        };
        evaluate_query(
            engine,
            &parse_query(query).unwrap(),
            PageRequest::new(offset, limit).sorted(Some(sort)),
            &CancellationToken::new(),
        )
        .unwrap()
    }

    fn search(engine: &QueryEngine, query: &str) -> Vec<String> {
        let page = page(engine, query, 0, 100);
        page.rows().iter().map(|row| row.path().into()).collect()
    }

    #[test]
    fn multiple_words_score_exact_stems_boundaries_and_partial_names() {
        let ranking = Ranking::new(parse_query("report 1").unwrap().predicates());
        for (name, score) in [
            ("report 1.txt", 0),
            ("report 1.tar.gz", 2),
            ("report-11.txt", 2),
            ("report-21.txt", 6),
            ("report-21-1", 2),
            ("my report 1", 4),
            ("äreport-1", 6),
            ("my report", IN_FOLDER),
            ("other", 10),
        ] {
            assert_eq!(ranking.name(name), score, "{name}");
        }
    }

    #[test]
    fn better_names_come_first_and_newer_files_break_ties() {
        let engine = engine(&[
            ("C:/a/unreported.txt", 90),
            ("C:/a/annual report.pdf", 10),
            ("C:/a/report draft.txt", 10),
            ("C:/a/report old.txt", 5),
            ("C:/b/report.pdf", 1),
            ("C:/report/x.txt", 99),
        ]);
        assert_eq!(
            search(&engine, "Report"),
            [
                "C:/b/report.pdf",
                "C:/a/report draft.txt",
                "C:/a/report old.txt",
                "C:/a/annual report.pdf",
                "C:/a/unreported.txt",
                "C:/report/x.txt",
            ]
        );
        // Words in the folder count less than words in the name.
        assert_eq!(
            search(&engine, "a report")[..2],
            ["C:/a/annual report.pdf", "C:/a/report draft.txt"]
        );
        // Only filters: the newest first.
        assert_eq!(search(&engine, "ext:pdf")[0], "C:/a/annual report.pdf");
        assert_eq!(search(&engine, "b/rep"), ["C:/b/report.pdf"]);
    }

    #[test]
    fn preferred_files_come_first_when_their_name_matches() {
        let engine = engine(&[
            ("C:/a/report.pdf", 9),
            ("C:/a/old unreported.txt", 1),
            ("C:/report/readme.md", 5),
            ("D:/Звіти/Report B.txt", 1),
        ]);
        let preferred = [
            "c:\\A\\Old Unreported.txt",
            "C:/report/readme.md",
            "C:/gone/report.txt",
            "D:/звіти/report b.txt",
        ]
        .map(str::to_owned);
        let sort = SortOrder {
            field: SortField::Relevance,
            descending: false,
        };
        let page = PageRequest::new(0, 10).sorted(Some(sort));
        let query = parse_query("report").unwrap();
        let token = CancellationToken::new();
        let (page, _) = evaluate_search(&engine, &query, page, &preferred, &token).unwrap();
        let paths: Vec<_> = page.rows().iter().map(SearchResultRow::path).collect();
        assert_eq!(
            paths,
            [
                "C:/a/old unreported.txt",
                "D:/Звіти/Report B.txt",
                "C:/a/report.pdf",
                "C:/report/readme.md",
            ]
        );
    }

    #[test]
    fn files_of_programs_come_after_similar_files_of_the_user() {
        let engine = engine(&[
            ("C:/Users/Sam/AppData/Local/cache/notes.txt", 99),
            ("C:/Users/Sam/AppData/Roaming/Start Menu/notes app.lnk", 50),
            ("C:/Users/Sam/Documents/my notes.txt", 1),
            ("C:/Users/Sam/Documents/keynotes.txt", 1),
            ("C:/Windows/notes.txt", 98),
            ("C:/Users/Sam/Windows/notes plan.txt", 1),
        ]);
        assert_eq!(
            search(&engine, "notes"),
            [
                "C:/Users/Sam/AppData/Roaming/Start Menu/notes app.lnk",
                "C:/Users/Sam/Windows/notes plan.txt",
                "C:/Users/Sam/Documents/my notes.txt",
                "C:/Users/Sam/AppData/Local/cache/notes.txt",
                "C:/Windows/notes.txt",
                "C:/Users/Sam/Documents/keynotes.txt",
            ]
        );
    }

    #[test]
    fn pages_of_many_equal_matches_neither_repeat_nor_skip() {
        let files: Vec<_> = (0..10_000)
            .map(|i| (format!("C:/{:02}/item {i}.txt", i % 7), i % 5))
            .collect();
        let files: Vec<_> = files
            .iter()
            .map(|(path, at)| (path.as_str(), *at))
            .collect();
        let engine = engine(&files);
        let all = page(&engine, "item", 0, usize::MAX);
        assert_eq!(all.rows().len(), 10_000);
        assert_eq!(all.next_offset(), None);
        for offset in [0, 50, 4_090, 9_990, 10_000] {
            let part = page(&engine, "item", offset, 50);
            let end = (offset + 50).min(10_000);
            assert_eq!(part.rows(), &all.rows()[offset..end]);
            assert_eq!(part.next_offset().is_some(), offset + 50 < 10_000);
        }
        assert!(page(&engine, "item", 0, 0).rows().is_empty());
    }
}
