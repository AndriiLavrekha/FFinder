//! Small edits layered over a folder's immutable partition.
use super::*;
use std::collections::{BTreeMap, HashSet};

const NONE: u32 = u32::MAX;

/// The checked paths as a tree of names. It finds their rows without building
/// the path of every row.
struct Wanted<'a> {
    children: HashMap<(u32, &'a str), u32>,
    checks: Vec<Option<&'a PathCheck>>,
}

impl<'a> Wanted<'a> {
    fn new(checks: &'a BTreeMap<String, PathCheck>) -> Self {
        let mut tree = Self {
            children: HashMap::new(),
            checks: vec![None],
        };
        for (path, check) in checks {
            let mut node = 0;
            for name in path.split('/') {
                node = *tree.children.entry((node, name)).or_insert_with(|| {
                    tree.checks.push(None);
                    tree.checks.len() as u32 - 1
                });
            }
            tree.checks[node as usize] = Some(check);
        }
        tree
    }

    fn child(&self, node: u32, name: &str) -> u32 {
        match node {
            NONE => NONE,
            _ => self.children.get(&(node, name)).copied().unwrap_or(NONE),
        }
    }

    fn check(&self, node: u32) -> Option<&'a PathCheck> {
        *self.checks.get(node as usize)?
    }

    /// The node of every folder, or `NONE`.
    fn folders(&self, rows: &Rows) -> Vec<u32> {
        let mut nodes = vec![0; rows.folder_parents.len()];
        for folder in 1..nodes.len() {
            let parent = nodes[rows.folder_parents[folder] as usize];
            if parent == NONE {
                nodes[folder] = NONE;
                continue;
            }
            let name = rows.names.folded(rows.folder_names[folder]);
            nodes[folder] = self.child(parent, name.trim_end_matches('/'));
        }
        nodes
    }

    fn row(&self, folders: &[u32], rows: &Rows, row: u32) -> u32 {
        match folders[rows.folders[row as usize] as usize] {
            NONE => NONE,
            folder => self.child(folder, rows.names.folded(rows.row_names[row as usize])),
        }
    }
}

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

fn merge(
    base: &Partition,
    visible: impl Fn(&u32) -> bool,
    documents: &[SearchDocument],
) -> FolderRows {
    let mut merged = FolderRows::from_rows(Rows::clone(&base.rows));
    merged.retain(|row| visible(&row));
    for document in documents {
        merged.push(document);
    }
    merged
}

impl QueryEngine {
    /// Moves the changes since the last full scan into the main rows.
    #[must_use]
    pub fn merge_folder(&self, generation: SnapshotGeneration, id: &str) -> Self {
        let mut parts = self
            .partitions
            .iter()
            .filter(|part| part.folder_id() == Some(id));
        let (Some(base), overlay) = (parts.next(), parts.next()) else {
            return self.clone();
        };
        if overlay.is_none() && base.hidden.is_empty() {
            return self.clone();
        }
        let rows: Vec<_> = overlay
            .into_iter()
            .flat_map(|part| part.visible().map(|row| part.rows.document(row)))
            .collect();
        let merged = merge(base, |row| !base.is_hidden(*row), &rows);
        self.rebuild_folder(generation, id, merged)
    }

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

        let tree = Wanted::new(&wanted);
        let parts: Vec<_> = [(true, Some(base)), (false, overlay)]
            .into_iter()
            .filter_map(|(in_base, part)| Some((in_base, part?)))
            .map(|(in_base, part)| (in_base, part, tree.folders(&part.rows)))
            .collect();
        let mut found = HashMap::new();
        let mut count = 0;
        let mut last_id = 0;
        for (in_base, part, folders) in &parts {
            count += part.rows.len() - part.hidden.len();
            last_id = last_id.max(part.rows.last_id());
            for row in part.visible() {
                let node = tree.row(folders, &part.rows, row);
                if tree.check(node).is_some()
                    && found
                        .insert(node, (*in_base, row, part.rows.document(row)))
                        .is_some()
                {
                    return FolderPatch::NeedsScan;
                }
            }
        }
        // By path again. A path without a row has no entry.
        let found: HashMap<&str, _> = wanted
            .keys()
            .filter_map(|key| {
                let node = key.split('/').fold(0, |node, name| tree.child(node, name));
                Some((key.as_str(), found.remove(&node)?))
            })
            .collect();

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
            let old = found.get(key.as_str());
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
                if *in_base {
                    hidden.push(*row);
                } else {
                    dropped.insert(*row);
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
            let is = |set: &dyn Fn(&str) -> bool| -> Vec<bool> {
                let check = |check: &Option<&PathCheck>| {
                    check.is_some_and(|check| set(&normalize_path(&check.path)))
                };
                tree.checks.iter().map(check).collect()
            };
            let (is_replaced, is_listed) = (
                is(&|path| replaced.contains(path)),
                is(&|path| listed.contains(path)),
            );
            let marked = |marks: &[bool], node: u32| marks.get(node as usize) == Some(&true);
            let present = |node: u32| {
                tree.check(node)
                    .is_some_and(|check| check.document.is_some())
            };
            for (in_base, part, nodes) in &parts {
                let rows = &part.rows;
                // Folders with nothing left inside.
                let mut gone = vec![false; nodes.len()];
                for folder in 1..nodes.len() {
                    let parent = rows.folder_parents[folder] as usize;
                    gone[folder] = gone[parent]
                        || marked(&is_replaced, nodes[folder])
                        || (marked(&is_listed, nodes[parent]) && !present(nodes[folder]));
                }
                for row in part.visible() {
                    let folder = rows.folders[row as usize] as usize;
                    if !gone[folder] && !marked(&is_listed, nodes[folder]) {
                        continue;
                    }
                    // Checked paths are handled above.
                    if tree.check(tree.row(nodes, rows, row)).is_some() {
                        continue;
                    }
                    if *in_base {
                        hidden.push(row);
                    } else {
                        dropped.insert(row);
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
            .flat_map(|part| part.visible().map(|row| (row, &part.rows)))
            .filter(|(row, _)| !dropped.contains(row))
            .map(|(row, rows)| rows.document(row))
            .collect();
        rows.append(&mut added);
        hidden.sort_unstable();
        let mut is_hidden = vec![false; base.rows.len()];
        for row in &hidden {
            is_hidden[*row as usize] = true;
        }
        let visible = |row: &u32| !is_hidden[*row as usize];
        if hidden.len() + rows.len() > MAX_OVERLAY_ROWS {
            let merged = merge(base, visible, &rows);
            return FolderPatch::Updated(self.rebuild_folder(generation, id, merged));
        }
        let sorted = base.sorted.lock().unwrap_or_else(|e| e.into_inner());
        let sorted = sorted
            .as_ref()
            .map(|(field, order)| (*field, order.iter().copied().filter(visible).collect()));
        let overlay_at = overlay.is_some().then_some(base_at + 1);
        let mut folder_sizes = base
            .folder_sizes
            .counted(&base.rows, (0..base.rows.len() as u32).filter(visible));
        let overlay = (!rows.is_empty()).then(|| {
            let mut overlay = Partition::build(rows.into());
            folder_sizes.join(&base.rows, &mut overlay.folder_sizes, &overlay.rows);
            Arc::new(overlay)
        });
        let patched = Partition {
            folder_sizes,
            estimated_bytes: base.estimated_bytes,
            provisional: false,
            files: base.files.iter().copied().filter(visible).collect(),
            hidden,
            sorted: Mutex::new(sorted),
            refinement: Mutex::default(),
            saved_as: Arc::clone(&base.saved_as),
            rows: Arc::clone(&base.rows),
        };
        let mut partitions = self.partitions.clone();
        partitions[base_at] = Arc::new(patched);
        if let Some(at) = overlay_at {
            partitions.remove(at);
        }
        if let Some(overlay) = overlay {
            partitions.insert(base_at + 1, overlay);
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

    /// Folder sizes after changes equal those of a new index with the same
    /// rows, also after a restart from the saved files.
    #[test]
    fn folder_sizes_count_everything_inside_and_follow_changes() {
        let folder = |name| doc(0, name, ItemKind::Directory, 0);
        let mut documents = vec![
            folder("Big"),
            file("Big/a.bin", 700),
            folder("Big/in"),
            file("Big/in/b.bin", 30),
            folder("Big/in/deep"),
            file("Big/in/deep/c.bin", 5),
            folder("empty"),
            file("big.txt", 9),
        ];
        for (id, document) in (1..).zip(&mut documents) {
            document.item_id = ItemId::new(id);
        }
        let sizes = |engine: &QueryEngine| -> Vec<_> {
            let page = PageRequest::new(0, 50).sorted(Some(SortOrder {
                field: SortField::Size,
                descending: true,
            }));
            let query = parse_query("type:folder").unwrap();
            evaluate_query(engine, &query, page, &CancellationToken::new())
                .unwrap()
                .rows()
                .iter()
                .map(|row| {
                    let name = row.path().strip_prefix("C:/r/").unwrap().to_owned();
                    (name, row.metadata().unwrap().size_bytes)
                })
                .collect()
        };
        let expect = |engine: &QueryEngine, expected: &[(&str, u64)]| {
            let expected: Vec<_> = expected.iter().map(|(n, s)| (n.to_string(), *s)).collect();
            assert_eq!(sizes(engine), expected);
            let fresh = QueryEngine::build(engine.generation, engine.documents().collect());
            assert_eq!(sizes(&fresh), expected);
        };
        let start = SnapshotGeneration::new(1);
        let none = QueryEngine::build(start, Vec::new());
        let engine = none.rebuild_folder(start, "r", documents);
        let state = SavedState {
            journal: Some((1, 1)),
            ..Default::default()
        };
        let main = engine.encode_folder("r", "rules", &state).unwrap();
        engine.mark_saved("r", snapshot_key(&main).unwrap());
        expect(
            &engine,
            &[
                ("Big", 735),
                ("Big/in", 35),
                ("Big/in/deep", 5),
                ("empty", 0),
            ],
        );
        assert_eq!(search(&engine, "size:>30 type:folder").len(), 2);
        assert_eq!(search(&engine, "size:>30").len(), 3);

        // A changed, a new and a deleted file, and a new folder.
        let engine = updated(
            &engine,
            vec![
                check("Big/in/b.bin", Some(file("Big/in/b.bin", 100))),
                check("Big/in/deep/d.bin", Some(file("Big/in/deep/d.bin", 1000))),
                check("Big/in/deep/c.bin", None),
                PathCheck {
                    contents: true,
                    ..check("Big/new", Some(folder("Big/new")))
                },
                check("Big/new/e.bin", Some(file("Big/new/e.bin", 2))),
            ],
        );
        let after = [
            ("Big", 1802),
            ("Big/in", 1100),
            ("Big/in/deep", 1000),
            ("Big/new", 2),
            ("empty", 0),
        ];
        expect(&engine, &after);
        let root = std::path::Path::new("C:/r");
        let update = engine.encode_update("r", "rules", &state).unwrap();
        let restored = none.restore_folder(start, "r", root, "rules", &main, 100);
        let (restored, _) = restored.unwrap();
        assert_eq!(sizes(&restored)[0].1, 735);
        let restored = restored.restore_update("r", root, "rules", &update, 100);
        expect(&restored.unwrap().0, &after);
        expect(
            &engine.merge_folder(SnapshotGeneration::new(3), "r"),
            &after,
        );
        // The first file of an empty folder, and a folder that has a new date
        // while its contents stay the same.
        let mut dated = folder("Big/in");
        dated.times.modified = 5;
        let engine = updated(
            &engine,
            vec![
                check("empty/first.bin", Some(file("empty/first.bin", 3))),
                check("Big/in", Some(dated)),
            ],
        );
        let mut later = after;
        later[3] = ("empty", 3);
        later[4] = ("Big/new", 2);
        expect(&engine, &later);
        // Only deletions, so there may be no newer rows at all.
        let engine = updated(&engine, vec![check("Big/a.bin", None)]);
        assert_eq!(sizes(&engine)[0], ("Big".to_owned(), 1102));
    }

    fn doc(id: u64, name: &str, kind: ItemKind, size: u64) -> SearchDocument {
        SearchDocument::new_with_source(
            ItemId::new(id),
            format!("C:/r/{name}"),
            name.rsplit('/').next().unwrap(),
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
        assert!(
            removed
                .encode_folder("r", "config", &SavedState::default())
                .is_none()
        );
        assert!(
            merged
                .encode_folder("r", "config", &SavedState::default())
                .is_some()
        );
    }

    #[test]
    fn a_saved_update_restores_the_changed_folder() {
        let state = |usn, partial| SavedState {
            journal: Some((7, usn)),
            scanned_at: 5,
            partial,
        };
        let base = engine();
        assert!(base.encode_update("r", "c", &state(1, false)).is_none());
        let main = base.encode_folder("r", "c", &state(1, false)).unwrap();
        base.mark_saved("r", snapshot_key(&main).unwrap());
        let next = updated(
            &base,
            vec![
                check("b.txt", None),
                check("aa.txt", Some(file("aa.txt", 2))),
            ],
        );
        let update = next.encode_update("r", "c", &state(2, true)).unwrap();

        let empty = QueryEngine::build(SnapshotGeneration::new(1), vec![]);
        let root = std::path::Path::new("C:/r");
        let restore = |bytes: &[u8]| {
            empty.restore_folder(SnapshotGeneration::new(3), "r", root, "c", bytes, 100)
        };
        let (restored, saved) = restore(&main).unwrap();
        assert_eq!(saved, state(1, false));
        assert_eq!(browse(&restored), browse(&base));
        let apply =
            |engine: &QueryEngine, bytes: &[u8]| engine.restore_update("r", root, "c", bytes, 100);
        let (current, saved) = apply(&restored, &update).unwrap();
        assert_eq!(saved, state(2, true));
        assert_eq!(browse(&current), browse(&next));
        assert!(current.documents().eq(next.documents()));
        // It accepts further changes and can be saved again.
        let last = updated(&current, vec![check("aa.txt", None)]);
        assert_eq!(browse(&last), ["C:/r/a.txt", "C:/r/c.txt"]);
        assert!(last.is_saved("r"));
        let merged = next.merge_folder(SnapshotGeneration::new(4), "r");
        assert_eq!(browse(&merged), browse(&next));
        assert!(!merged.is_saved("r"));

        // Neither file is accepted in place of the other, or damaged.
        assert!(restore(&update).is_none());
        assert!(apply(&restored, &main).is_none());
        for len in 0..update.len() {
            assert!(apply(&restored, &update[..len]).is_none());
        }
        let other = merged.encode_folder("r", "c", &state(3, false)).unwrap();
        assert!(apply(&restore(&other).unwrap().0, &update).is_none());
    }
}
