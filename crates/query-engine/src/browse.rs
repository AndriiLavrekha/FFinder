use super::*;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SortField {
    Name,
    Path,
    Size,
    Modified,
    Created,
    Kind,
    Source,
    /// Best match first. Without a query this is the path order.
    Relevance,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct SortOrder {
    pub field: SortField,
    pub descending: bool,
}

impl SearchDocument {
    pub fn path_order(&self) -> (&str, &str) {
        (&self.normalized_path, &self.path)
    }
    pub fn result_row(&self) -> SearchResultRow {
        SearchResultRow::new_with_source(self.item_id(), self.path(), self.source().clone())
            .with_metadata(self.kind, self.size_bytes, self.modified_yyyymmdd)
            .with_times(self.times)
    }
}

impl Partition {
    pub(super) fn number(&self, row: u32, field: SortField) -> u64 {
        let (rows, at) = (&*self.rows, row as usize);
        match field {
            // Other items show no size and sort below an empty file.
            SortField::Size if rows.kinds[at] != ItemKind::Other => {
                self.size(row).saturating_add(1)
            }
            SortField::Modified => u64::from(rows.days[at]) << 32 | u64::from(rows.modified[at]),
            SortField::Created => rows.created[at].into(),
            SortField::Kind => {
                let name = rows.names.folded(rows.display_name(row));
                file_type::type_rank(name, rows.kinds[at])
            }
            _ => 0,
        }
    }
}

impl QueryEngine {
    /// Compares two rows, each given as partition and row. Equal values fall
    /// back to the path.
    pub(super) fn compare(&self, a: (u32, u32), b: (u32, u32), sort: SortOrder) -> Ordering {
        let rows = |part: u32| &*self.partitions[part as usize].rows;
        let (a_rows, b_rows) = (rows(a.0), rows(b.0));
        let order = match sort.field {
            SortField::Path | SortField::Relevance => Ordering::Equal,
            SortField::Name => {
                let name = |rows: &Rows, row| rows.display_name(row);
                let a = a_rows.names.folded(name(a_rows, a.1));
                a.cmp(b_rows.names.folded(name(b_rows, b.1)))
            }
            SortField::Source => a_rows.source.label().cmp(b_rows.source.label()),
            field => {
                let number = |(part, row)| self.partitions[part as usize].number(row, field);
                number(a).cmp(&number(b))
            }
        }
        .then_with(|| {
            if a.0 == b.0 {
                // Rows are stored in path order.
                a.1.cmp(&b.1)
            } else {
                a_rows.compare_paths(a.1, b_rows, b.1)
            }
        });
        if sort.descending {
            order.reverse()
        } else {
            order
        }
    }
}

impl Partition {
    pub(super) fn file_order(rows: &Rows) -> Vec<u32> {
        let mut order: Vec<_> = (0..rows.len() as u32)
            .filter(|row| rows.kinds[*row as usize] == ItemKind::File)
            .collect();
        order.shrink_to_fit();
        order
    }

    /// Ascending file order, or `None` when path order already matches. A
    /// partition has a single source, so sorting by source changes nothing.
    fn sorted_files(&self, field: SortField) -> Option<Arc<[u32]>> {
        if matches!(
            field,
            SortField::Path | SortField::Source | SortField::Relevance
        ) {
            return None;
        }
        // Concurrent requests wait for one sort instead of repeating it.
        let mut cached = self.sorted.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, order)) = cached.as_ref().filter(|(cached, _)| *cached == field) {
            return Some(Arc::clone(order));
        }
        let rows = &*self.rows;
        let mut order = self.files.clone();
        // Stable sorts keep path order for equal values.
        if field == SortField::Name {
            let ranks = rows.names.ranks();
            order.sort_by_key(|row| ranks[rows.display_name(*row) as usize]);
        } else {
            order.sort_by_cached_key(|row| self.number(*row, field));
        }
        let order: Arc<[u32]> = order.into();
        *cached = Some((field, Arc::clone(&order)));
        Some(order)
    }
}

impl QueryEngine {
    #[must_use]
    pub fn file_count(&self) -> usize {
        self.partitions.iter().map(|p| p.files.len()).sum()
    }

    /// Merge immutable per-root orders without visiting every earlier row.
    pub fn browse_files(
        &self,
        page: PageRequest,
        token: &CancellationToken,
    ) -> Result<Vec<SearchResultRow>, QueryEvaluationError> {
        let sort = page.sort.unwrap_or(SortOrder {
            field: SortField::Path,
            descending: false,
        });
        let mut orders = Vec::with_capacity(self.partitions.len());
        for part in &self.partitions {
            token.check()?;
            orders.push(part.sorted_files(sort.field));
        }
        let files = |root: usize| -> &[u32] {
            orders[root]
                .as_deref()
                .unwrap_or(&self.partitions[root].files)
        };
        let head = |root: usize, position: usize| {
            let files = files(root);
            let at = if sort.descending {
                files.len().checked_sub(position.checked_add(1)?)?
            } else {
                position
            };
            Some(Head {
                engine: self,
                row: (root as u32, *files.get(at)?),
                root,
                position,
                sort,
            })
        };
        token.check()?;
        let count = orders.len();
        let mut positions = vec![0_usize; count];
        let mut skip = page.offset;
        // The list whose entry after an equal share comes first cannot reach
        // the page with that share, so all of it can be skipped.
        while skip > 0 && skip >= count {
            token.check()?;
            let share = skip / count.max(1);
            let first = (0..count)
                .filter_map(|root| head(root, positions[root].checked_add(share - 1)?))
                .max();
            let Some(first) = first else {
                return Ok(Vec::new());
            };
            positions[first.root] += share;
            skip -= share;
        }
        let mut heads: BinaryHeap<_> = (0..count)
            .filter_map(|root| head(root, positions[root]))
            .collect();
        let mut rows = Vec::new();
        while rows.len() < page.limit {
            token.check()?;
            let Some(first) = heads.pop() else {
                break;
            };
            if skip == 0 {
                rows.push(self.partitions[first.root].result_row(first.row.1));
            } else {
                skip -= 1;
            }
            heads.extend(head(first.root, first.position + 1));
        }
        Ok(rows)
    }
}

/// The next unread file of one root. The heap pops the smallest first.
struct Head<'a> {
    engine: &'a QueryEngine,
    row: (u32, u32),
    root: usize,
    position: usize,
    sort: SortOrder,
}

impl Ord for Head<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        self.engine
            .compare(other.row, self.row, self.sort)
            .then(other.root.cmp(&self.root))
    }
}
impl PartialOrd for Head<'_> {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Head<'_> {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Head<'_> {}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn path_pages_merge_overlapping_ranges_and_ignore_directories() {
        let mut docs = vec![];
        for (root, from) in [("second", 1), ("first", 0)] {
            for i in (0..124).rev() {
                let n = i * 2 + from;
                let path = format!("{}:/{n:04}.txt", if n % 3 == 0 { "c" } else { "C" });
                docs.push(SearchDocument::new_with_source(
                    ItemId::new(i),
                    &path,
                    &path[3..],
                    ItemKind::File,
                    n,
                    20261222 - (n % 7) as u32,
                    SearchResultSource::folder_root(root),
                ));
            }
        }
        docs.push(SearchDocument::new(
            ItemId::new(0),
            "C:/0000",
            "0000",
            ItemKind::Directory,
            0,
            0,
        ));
        let engine = QueryEngine::build(SnapshotGeneration::new(1), docs);
        assert_eq!(engine.file_count(), 248);
        for start in [0, 1, 99, 100, 200, 248, usize::MAX] {
            let rows = engine
                .browse_files(PageRequest::new(start, 100), &CancellationToken::new())
                .unwrap();
            assert_eq!(
                rows.iter()
                    .map(|r| r.metadata().unwrap().size_bytes as usize)
                    .collect::<Vec<_>>(),
                (start..start.saturating_add(100).min(248)).collect::<Vec<_>>()
            );
        }
        let token = CancellationToken::new();
        let all = PageRequest::new(0, 248);
        for field in [
            SortField::Name,
            SortField::Path,
            SortField::Size,
            SortField::Modified,
            SortField::Created,
            SortField::Kind,
            SortField::Source,
        ] {
            for descending in [false, true] {
                let order = SortOrder { field, descending };
                let sort = Some(order);
                let mut expected: Vec<_> = (0..)
                    .zip(&engine.partitions)
                    .flat_map(|(part, rows)| rows.files.iter().map(move |row| (part, *row)))
                    .collect();
                expected.sort_by(|a, b| engine.compare(*a, *b, order));
                let expected: Vec<_> = expected
                    .iter()
                    .map(|(part, row)| engine.partitions[*part as usize].rows.path(*row))
                    .collect();
                let browsed = engine.browse_files(all.sorted(sort), &token).unwrap();
                assert_eq!(
                    browsed.iter().map(|r| r.path()).collect::<Vec<_>>(),
                    expected
                );
                let query = parse_query("type:file").unwrap();
                for start in [0, 1, 99, 200, 247, 248, usize::MAX] {
                    let page = PageRequest::new(start, 100).sorted(sort);
                    let slice = browsed.iter().skip(start).take(100).cloned();
                    let slice: Vec<_> = slice.collect();
                    assert_eq!(engine.browse_files(page, &token).unwrap(), slice);
                    let found = evaluate_query(&engine, &query, page, &token).unwrap();
                    assert_eq!(found.rows(), slice);
                    assert_eq!(found.next_offset(), (start < 148).then(|| start + 100));
                }
            }
        }
        token.cancel();
        assert!(
            engine
                .browse_files(PageRequest::new(0, 100), &token)
                .is_err()
        );
    }
}
