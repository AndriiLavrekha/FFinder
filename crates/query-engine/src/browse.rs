use super::*;
use std::cmp::Reverse;
use std::collections::BinaryHeap;

impl SearchDocument {
    pub fn path_order(&self) -> (&str, &str) {
        (&self.normalized_path, &self.path)
    }
    pub fn result_row(&self) -> SearchResultRow {
        SearchResultRow::new_with_source(self.item_id(), self.path(), self.source().clone())
            .with_metadata(self.kind, self.size_bytes, self.modified_yyyymmdd)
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

    fn file(&self, position: usize) -> &SearchDocument {
        &self.rows.documents[self.files[position] as usize]
    }
}

impl QueryEngine {
    #[must_use]
    pub fn file_count(&self) -> usize {
        self.partitions.iter().map(|p| p.files.len()).sum()
    }

    /// Merge immutable per-root path orders. Skip whole runs before the
    /// requested page without cloning paths or visiting every earlier row.
    pub fn browse_files(
        &self,
        page: PageRequest,
        token: &CancellationToken,
    ) -> Result<Vec<SearchResultRow>, QueryEvaluationError> {
        token.check()?;
        let mut heads = BinaryHeap::new();
        for (root, part) in self.partitions.iter().enumerate() {
            if !part.files.is_empty() {
                heads.push(Reverse((part.file(0).path_order(), root, 0usize)));
            }
        }
        let mut skip = page.offset;
        let mut rows = Vec::new();
        while rows.len() < page.limit {
            token.check()?;
            let Some(Reverse((_, root, pos))) = heads.pop() else {
                break;
            };
            let part = &self.partitions[root];
            let next = if skip == 0 {
                rows.push(part.file(pos).result_row());
                pos + 1
            } else {
                let bound = pos + skip.min(part.files.len() - pos);
                let end = if let Some(&Reverse((other, other_root, _))) = heads.peek() {
                    pos + part.files[pos..bound].partition_point(|&i| {
                        (part.rows.documents[i as usize].path_order(), root) < (other, other_root)
                    })
                } else {
                    bound
                };
                skip -= end - pos;
                end
            };
            if next < part.files.len() {
                heads.push(Reverse((part.file(next).path_order(), root, next)));
            }
        }
        Ok(rows)
    }
}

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
                    20261222,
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
        token.cancel();
        assert!(
            engine
                .browse_files(PageRequest::new(0, 100), &token)
                .is_err()
        );
    }
}
