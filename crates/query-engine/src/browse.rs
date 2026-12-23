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

    fn number(&self, field: SortField) -> u64 {
        match field {
            // Only files show a size. Everything else sorts below an empty file.
            SortField::Size if self.kind == ItemKind::File => self.size_bytes.saturating_add(1),
            SortField::Modified => {
                u64::from(self.modified_yyyymmdd) << 32 | u64::from(self.times.modified)
            }
            SortField::Created => self.times.created.into(),
            SortField::Kind => match self.kind {
                ItemKind::File => 0,
                ItemKind::Directory => 1,
                ItemKind::Other => 2,
            },
            _ => 0,
        }
    }

    /// Equal values fall back to the path.
    pub(super) fn compare(&self, other: &Self, sort: SortOrder) -> Ordering {
        let order = match sort.field {
            SortField::Path => Ordering::Equal,
            SortField::Name => self.normalized_name().cmp(other.normalized_name()),
            SortField::Source => self.source.label().cmp(other.source.label()),
            field => self.number(field).cmp(&other.number(field)),
        }
        .then_with(|| self.path_order().cmp(&other.path_order()));
        if sort.descending {
            order.reverse()
        } else {
            order
        }
    }
}

impl Partition {
    pub(super) fn file_order(documents: &[SearchDocument]) -> Vec<u32> {
        let mut order: Vec<_> = documents
            .iter()
            .enumerate()
            .filter(|(_, doc)| doc.kind == ItemKind::File)
            .map(|(i, _)| i as u32)
            .collect();
        order.sort_unstable_by(|a, b| {
            documents[*a as usize]
                .path_order()
                .cmp(&documents[*b as usize].path_order())
                .then(a.cmp(b))
        });
        order.shrink_to_fit();
        order
    }

    /// Ascending file order, or `None` when path order already matches. A
    /// partition has a single source, so sorting by source changes nothing.
    fn sorted_files(&self, field: SortField) -> Option<Arc<[u32]>> {
        if matches!(field, SortField::Path | SortField::Source) {
            return None;
        }
        // Concurrent requests wait for one sort instead of repeating it.
        let mut cached = self.sorted.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, order)) = cached.as_ref().filter(|(cached, _)| *cached == field) {
            return Some(Arc::clone(order));
        }
        let documents = &self.rows.documents;
        let mut order = self.files.clone();
        // Stable sorts keep path order for equal values.
        if field == SortField::Name {
            order.sort_by_cached_key(|row| {
                let name = documents[*row as usize].normalized_name();
                // Most names differ here, which avoids reading the string.
                let mut start = [0; 8];
                let length = name.len().min(8);
                start[..length].copy_from_slice(&name.as_bytes()[..length]);
                (start, name)
            });
        } else {
            order.sort_by_cached_key(|row| documents[*row as usize].number(field));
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

    /// Merge immutable per-root orders. Skip whole runs before the
    /// requested page without cloning paths or visiting every earlier row.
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
                files.len().checked_sub(position + 1)?
            } else {
                position
            };
            Some(Head {
                document: &self.partitions[root].rows.documents[*files.get(at)? as usize],
                root,
                position,
                sort,
            })
        };
        token.check()?;
        let mut heads: BinaryHeap<_> = (0..orders.len()).filter_map(|r| head(r, 0)).collect();
        let mut skip = page.offset;
        let mut rows = Vec::new();
        while rows.len() < page.limit {
            token.check()?;
            let Some(first) = heads.pop() else {
                break;
            };
            let (root, pos) = (first.root, first.position);
            let next = if skip == 0 {
                rows.push(first.document.result_row());
                pos + 1
            } else {
                let files = files(root);
                let bound = pos + skip.min(files.len() - pos);
                let end = if let Some(other) = heads.peek() {
                    let before = |&row: &u32| {
                        self.partitions[root].rows.documents[row as usize]
                            .compare(other.document, sort)
                            .then(root.cmp(&other.root))
                            .is_lt()
                    };
                    pos + if sort.descending {
                        let run = &files[files.len() - bound..files.len() - pos];
                        run.len() - run.partition_point(|row| !before(row))
                    } else {
                        files[pos..bound].partition_point(before)
                    }
                } else {
                    bound
                };
                skip -= end - pos;
                end
            };
            heads.extend(head(root, next));
        }
        Ok(rows)
    }
}

/// The next unread file of one root. The heap pops the smallest first.
struct Head<'a> {
    document: &'a SearchDocument,
    root: usize,
    position: usize,
    sort: SortOrder,
}

impl Ord for Head<'_> {
    fn cmp(&self, other: &Self) -> Ordering {
        other
            .document
            .compare(self.document, self.sort)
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
                let mut expected: Vec<_> = engine
                    .documents()
                    .filter(|doc| doc.kind == ItemKind::File)
                    .collect();
                expected.sort_by(|a, b| a.compare(b, order));
                let expected: Vec<_> = expected.iter().map(|doc| doc.path()).collect();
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
