//! Small edits layered over a folder's immutable partition.
use super::*;
use std::collections::{BTreeMap, HashSet};

/// Hidden and overlay rows allowed before they are merged into the main rows.
/// Each batch indexes the overlay again, and a merge indexes every row again.
pub const MAX_OVERLAY_ROWS: usize = 32 * 1024;

/// The current state of one path on disk. `None` means nothing indexable.
#[derive(Clone, Debug)]
pub struct PathCheck {
    pub path: String,
    pub document: Option<SearchDocument>,
    /// The checks list everything inside this folder. Indexed rows below it
    /// that have no check of their own are gone.
    pub contents: bool,
    /// The checks list the direct children of this folder. Other indexed
    /// children are gone, with everything inside them.
    pub children: bool,
}

#[derive(Debug)]
pub enum FolderPatch {
    Unchanged,
    Updated(QueryEngine),
    /// The change cannot be applied safely to single rows.
    NeedsScan,
}

impl QueryEngine {
    #[must_use]
    pub fn patch_folder(
        &self,
        generation: SnapshotGeneration,
        id: &str,
        checks: Vec<PathCheck>,
        max_entries: usize,
    ) -> FolderPatch {
        let slots: Vec<_> = (0..self.partitions.len())
            .filter(|&at| self.partitions[at].folder_id() == Some(id))
            .collect();
        let (base_at, overlay) = match slots[..] {
            [base] => (base, None),
            [base, overlay] if overlay == base + 1 => (base, Some(&self.partitions[overlay])),
            _ => return FolderPatch::NeedsScan,
        };
        let base = &self.partitions[base_at];
        if base.provisional {
            return FolderPatch::NeedsScan;
        }

        // Sorted keys keep new row IDs and overlay order deterministic.
        let mut wanted: BTreeMap<String, PathCheck> = BTreeMap::new();
        for check in checks {
            let path = check.path.clone();
            if let Some(previous) = wanted.insert(normalize_path(&path), check)
                && previous.path != path
            {
                return FolderPatch::NeedsScan;
            }
        }

        // shortcut: one pass over every row per batch, replace with a path
        // lookup if this shows up in measurements of multi-million row roots.
        let mut found = HashMap::new();
        let mut count = 0;
        let mut last_id = 0;
        for (in_base, part) in [(true, Some(base)), (false, overlay)] {
            for (row, doc) in part.into_iter().flat_map(|part| part.visible()) {
                count += 1;
                last_id = last_id.max(doc.item_id.get());
                if wanted.contains_key(&*doc.normalized_path)
                    && found
                        .insert(&*doc.normalized_path, (in_base, row, doc))
                        .is_some()
                {
                    return FolderPatch::NeedsScan;
                }
            }
        }

        let is_folder = SearchDocument::is_folder;
        // Rows of a folder that the last full scan did not reach stay out.
        // Only the root itself has no row.
        let listed: HashSet<&str> = wanted
            .iter()
            .filter(|(key, check)| {
                let old = found.get(key.as_str());
                check.children
                    && (check.document.is_none() || old.is_some_and(|(_, _, doc)| is_folder(doc)))
            })
            .map(|(key, _)| key.as_str())
            .collect();
        let unreached = |key: &str| {
            key.rsplit_once('/').is_some_and(|(parent, _)| {
                !listed.contains(parent) && wanted.get(parent).is_some_and(|check| check.children)
            })
        };
        let mut hidden = base.hidden.clone();
        let mut dropped = HashSet::new();
        let mut added = Vec::new();
        let mut replaced = HashSet::new();
        for (key, check) in &wanted {
            let old = found.get(key.as_str()).copied();
            let was_folder = old.is_some_and(|(_, _, doc)| is_folder(doc));
            let now_folder = check.document.as_ref().is_some_and(is_folder);
            // New folders are always reported with their contents. This one is
            // older, but the last full scan reached a limit before it.
            if old.is_none() && !check.contents && (now_folder || unreached(key)) {
                continue;
            }
            if old.is_some_and(|(_, _, doc)| *doc.path != *check.path)
                || (now_folder && !was_folder && !check.contents)
            {
                return FolderPatch::NeedsScan;
            }
            if was_folder && (!now_folder || check.contents) {
                replaced.insert(key.clone());
            }
            if let (Some((_, _, old)), Some(new)) = (old, &check.document)
                && old.kind == new.kind
                && old.size_bytes == new.size_bytes
                && old.modified_yyyymmdd == new.modified_yyyymmdd
                && old.times == new.times
            {
                continue;
            }
            if let Some((in_base, row, _)) = old {
                if in_base {
                    hidden.push(row);
                } else {
                    dropped.insert(row);
                }
            }
            if let Some(mut document) = check.document.clone() {
                document.item_id = old.map_or_else(
                    || {
                        last_id += 1;
                        ItemId::new(last_id)
                    },
                    |(_, _, doc)| doc.item_id,
                );
                added.push(document);
            }
        }
        if !replaced.is_empty() || !listed.is_empty() {
            let present = |path: &str| {
                wanted
                    .get(path)
                    .is_some_and(|check| check.document.is_some())
            };
            let gone = |path: &str| {
                path.match_indices('/').any(|(end, _)| {
                    let child = path[end + 1..]
                        .find('/')
                        .map_or(path.len(), |at| end + 1 + at);
                    replaced.contains(&path[..end])
                        || (listed.contains(&path[..end]) && !present(&path[..child]))
                })
            };
            for (in_base, part) in [(true, Some(base)), (false, overlay)] {
                for (row, doc) in part.into_iter().flat_map(|part| part.visible()) {
                    if gone(&doc.normalized_path) && !wanted.contains_key(&*doc.normalized_path) {
                        if in_base {
                            hidden.push(row);
                        } else {
                            dropped.insert(row);
                        }
                    }
                }
            }
        }
        if hidden.len() == base.hidden.len() && dropped.is_empty() && added.is_empty() {
            return FolderPatch::Unchanged;
        }
        if count + added.len() > max_entries {
            return FolderPatch::NeedsScan;
        }
        let mut rows: Vec<_> = overlay
            .into_iter()
            .flat_map(|part| part.visible())
            .filter(|(row, _)| !dropped.contains(row))
            .map(|(_, doc)| doc.clone())
            .collect();
        rows.append(&mut added);
        hidden.sort_unstable();
        if hidden.len() + rows.len() > MAX_OVERLAY_ROWS {
            let kept = base
                .visible()
                .filter(|(row, _)| hidden.binary_search(row).is_err())
                .map(|(_, doc)| doc.clone());
            let rows = kept.chain(rows).collect();
            return FolderPatch::Updated(self.rebuild_folder(generation, id, rows));
        }
        let sorted = base.sorted.lock().unwrap_or_else(|e| e.into_inner());
        let sorted = sorted.as_ref().map(|(field, order)| {
            let visible = |row: &u32| hidden.binary_search(row).is_err();
            (*field, order.iter().copied().filter(visible).collect())
        });

        let mut patched = Partition {
            estimated_bytes: base.estimated_bytes,
            provisional: false,
            files: base.files.clone(),
            hidden,
            sorted: Mutex::new(sorted),
            rows: Arc::clone(&base.rows),
        };
        let hidden = &patched.hidden;
        patched
            .files
            .retain(|row| hidden.binary_search(row).is_err());
        let mut partitions = self.partitions.clone();
        partitions[base_at] = Arc::new(patched);
        if overlay.is_some() {
            partitions.remove(base_at + 1);
        }
        if !rows.is_empty() {
            partitions.insert(base_at + 1, Arc::new(Partition::build(rows)));
        }
        FolderPatch::Updated(Self {
            generation,
            partitions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(id: u64, name: &str, kind: ItemKind, size: u64) -> SearchDocument {
        SearchDocument::new_with_source(
            ItemId::new(id),
            format!("C:/r/{name}"),
            name,
            kind,
            size,
            20261223,
            SearchResultSource::folder_root("r"),
        )
    }
    fn file(name: &str, size: u64) -> SearchDocument {
        doc(0, name, ItemKind::File, size)
    }
    fn engine() -> QueryEngine {
        QueryEngine::build(
            SnapshotGeneration::new(1),
            vec![
                doc(1, "a.txt", ItemKind::File, 1),
                doc(2, "b.txt", ItemKind::File, 2),
                doc(3, "sub", ItemKind::Directory, 0),
                doc(4, "c.txt", ItemKind::File, 3),
            ],
        )
    }
    fn check(name: &str, document: Option<SearchDocument>) -> PathCheck {
        PathCheck {
            path: format!("C:/r/{name}"),
            document,
            contents: false,
            children: false,
        }
    }
    fn folder(name: &str) -> PathCheck {
        PathCheck {
            contents: true,
            ..check(name, Some(doc(0, name, ItemKind::Directory, 0)))
        }
    }
    fn patch(engine: &QueryEngine, checks: Vec<PathCheck>) -> FolderPatch {
        engine.patch_folder(SnapshotGeneration::new(2), "r", checks, 100)
    }
    fn updated(engine: &QueryEngine, checks: Vec<PathCheck>) -> QueryEngine {
        match patch(engine, checks) {
            FolderPatch::Updated(engine) => engine,
            other => panic!("expected an update, got {other:?}"),
        }
    }
    fn search(engine: &QueryEngine, query: &str) -> Vec<String> {
        evaluate_query(
            engine,
            &parse_query(query).unwrap(),
            PageRequest::new(0, 50),
            &CancellationToken::new(),
        )
        .unwrap()
        .rows()
        .iter()
        .map(|row| row.path().to_owned())
        .collect()
    }
    fn browse(engine: &QueryEngine) -> Vec<String> {
        engine
            .browse_files(PageRequest::new(0, 50), &CancellationToken::new())
            .unwrap()
            .iter()
            .map(|row| row.path().to_owned())
            .collect()
    }

    #[test]
    fn a_patched_folder_keeps_the_requested_order() {
        let by_size = PageRequest::new(0, 50).sorted(Some(SortOrder {
            field: SortField::Size,
            descending: true,
        }));
        let sizes = |engine: &QueryEngine| -> Vec<u64> {
            let rows = engine.browse_files(by_size, &CancellationToken::new());
            let rows = rows.unwrap();
            rows.iter()
                .map(|r| r.metadata().unwrap().size_bytes)
                .collect()
        };
        let base = engine();
        assert_eq!(sizes(&base), [3, 2, 1]);
        let next = updated(
            &base,
            vec![
                check("c.txt", None),
                check("a.txt", Some(file("a.txt", 9))),
                check("d.txt", Some(file("d.txt", 1))),
            ],
        );
        assert_eq!(sizes(&next), [9, 2, 1]);
        assert_eq!(sizes(&base), [3, 2, 1]);
    }

    #[test]
    fn rename_hides_the_old_row_and_keeps_the_file_list_in_path_order() {
        let base = engine();
        let next = updated(
            &base,
            vec![
                check("b.txt", None),
                check("aa.txt", Some(file("aa.txt", 2))),
            ],
        );
        assert_eq!(browse(&next), ["C:/r/a.txt", "C:/r/aa.txt", "C:/r/c.txt"]);
        assert_eq!(next.file_count(), 3);
        assert!(search(&next, "b.txt").is_empty());
        assert_eq!(search(&next, "aa.txt"), ["C:/r/aa.txt"]);
        assert_eq!(next.documents().count(), 4);
        assert_eq!(next.generation(), SnapshotGeneration::new(2));
        // The published snapshot is untouched.
        assert_eq!(search(&base, "b.txt"), ["C:/r/b.txt"]);
    }

    #[test]
    fn repeated_edits_replace_the_overlay_row() {
        let one = updated(&engine(), vec![check("b.txt", Some(file("b.txt", 20)))]);
        let two = updated(&one, vec![check("b.txt", Some(file("b.txt", 30)))]);
        assert_eq!(search(&two, "b.txt size:30"), ["C:/r/b.txt"]);
        assert!(search(&two, "b.txt size:20").is_empty());
        let gone = updated(&two, vec![check("b.txt", None)]);
        assert_eq!(browse(&gone), ["C:/r/a.txt", "C:/r/c.txt"]);
    }

    #[test]
    fn unchanged_and_unknown_missing_paths_publish_nothing() {
        let checks = vec![
            check("a.txt", Some(file("a.txt", 1))),
            check("sub", Some(doc(0, "sub", ItemKind::Directory, 0))),
            check("temp.tmp", None),
            // A folder that the last full scan did not reach.
            check("beyond", Some(doc(0, "beyond", ItemKind::Directory, 0))),
        ];
        assert!(matches!(patch(&engine(), checks), FolderPatch::Unchanged));
    }

    #[test]
    fn doubtful_changes_need_a_scan() {
        let folder = |name: &str| Some(doc(0, name, ItemKind::Directory, 0));
        for (case, checks) in [
            ("file became folder", vec![check("a.txt", folder("a.txt"))]),
            ("case differs", vec![check("A.txt", Some(file("A.txt", 1)))]),
            (
                "case conflict in batch",
                vec![
                    check("n.txt", Some(file("n.txt", 1))),
                    check("N.txt", Some(file("N.txt", 1))),
                ],
            ),
        ] {
            assert!(
                matches!(patch(&engine(), checks), FolderPatch::NeedsScan),
                "{case}"
            );
        }
        let new = || vec![check("d.txt", Some(file("d.txt", 1)))];
        let generation = SnapshotGeneration::new(2);
        assert!(matches!(
            engine().patch_folder(generation, "other", new(), 100),
            FolderPatch::NeedsScan
        ));
        assert!(matches!(
            engine().patch_folder(generation, "r", new(), 4),
            FolderPatch::NeedsScan
        ));
    }

    #[test]
    fn folder_changes_replace_everything_inside() {
        let one = updated(
            &engine(),
            vec![
                folder("sub"),
                check("sub/x.txt", Some(file("sub/x.txt", 1))),
                folder("sub/in"),
                check("sub/in/y.txt", Some(file("sub/in/y.txt", 1))),
                check("subway.txt", Some(file("subway.txt", 1))),
            ],
        );
        assert_eq!(search(&one, "path:sub").len(), 5);
        // Another folder took its place. Only listed rows stay.
        let two = updated(
            &one,
            vec![
                folder("sub"),
                check("sub/z.txt", Some(file("sub/z.txt", 1))),
            ],
        );
        let rest = ["C:/r/a.txt", "C:/r/b.txt", "C:/r/c.txt"];
        let mut expected = rest.to_vec();
        expected.extend(["C:/r/sub/z.txt", "C:/r/subway.txt"]);
        assert_eq!(browse(&two), expected);
        assert_eq!(search(&two, "type:folder"), ["C:/r/sub"]);
        // A plain date change does not touch the contents.
        let date = check("sub", Some(doc(0, "sub", ItemKind::Directory, 0)));
        assert!(matches!(patch(&two, vec![date]), FolderPatch::Unchanged));
        let mut expected = rest.to_vec();
        expected.push("C:/r/subway.txt");
        assert_eq!(browse(&updated(&two, vec![check("sub", None)])), expected);
        let as_file = updated(&two, vec![check("sub", Some(file("sub", 1)))]);
        expected.insert(3, "C:/r/sub");
        assert_eq!(browse(&as_file), expected);
        assert!(search(&as_file, "type:folder").is_empty());
    }

    #[test]
    fn a_large_overlay_merges_into_the_main_rows() {
        let mut checks: Vec<_> = (0..=MAX_OVERLAY_ROWS)
            .map(|i| {
                let name = format!("n{i}.txt");
                let document = Some(file(&name, 1));
                check(&name, document)
            })
            .collect();
        checks.push(check("b.txt", None));
        let generation = SnapshotGeneration::new(2);
        let FolderPatch::Updated(next) = engine().patch_folder(generation, "r", checks, usize::MAX)
        else {
            panic!("expected an update")
        };
        assert_eq!(next.partitions.len(), 1);
        assert!(next.partitions[0].hidden.is_empty());
        assert_eq!(next.file_count(), MAX_OVERLAY_ROWS + 3);
        assert!(search(&next, "b.txt").is_empty());
        assert_eq!(search(&next, "a.txt"), ["C:/r/a.txt"]);
        let mut ids: Vec<_> = next.documents().map(|doc| doc.item_id).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), next.documents().count());
    }

    #[test]
    fn a_full_scan_merges_the_overlay() {
        let removed = updated(&engine(), vec![check("b.txt", None)]);
        let rows = vec![
            doc(1, "a.txt", ItemKind::File, 1),
            doc(2, "b.txt", ItemKind::File, 2),
            doc(3, "sub", ItemKind::Directory, 0),
            doc(4, "c.txt", ItemKind::File, 3),
        ];
        // The rows equal the main partition, but one of them is still hidden.
        let merged = removed.replace_folder(SnapshotGeneration::new(3), "r", rows);
        assert_eq!(merged.generation(), SnapshotGeneration::new(3));
        assert_eq!(search(&merged, "b.txt"), ["C:/r/b.txt"]);
        assert!(removed.encode_folder("r", "config").is_none());
        assert!(merged.encode_folder("r", "config").is_some());
    }
}
