# Incremental Watcher Updates Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make single-file edits searchable in under 500 ms on a 100,000-file root without a full rescan.

**Architecture:** Each root keeps its immutable partition and gains a small overlay partition plus a list of hidden rows. Watchers wake the serve loop, which passes changed paths to the existing scan worker. The worker rechecks each path on disk and publishes a patched engine. Doubtful cases queue the existing full scan.

**Tech Stack:** Rust 2024, existing workspace crates, no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-23-incremental-watcher-design.md`

**Before any cargo command (Git Bash):**

```bash
export RUSTC="$(rustup which rustc)" RUSTDOC="$(rustup which rustdoc)" CARGO_TARGET_DIR=target/stable-msvc
```

The code below has not been compiled. Fix small compile errors in place, but keep the listed names and signatures. End every commit message with the attribution line required by the session.

## Files

| File | Change |
|---|---|
| `crates/query-engine/src/overlay.rs` | New: `PathCheck`, `FolderPatch`, `QueryEngine::patch_folder` |
| `crates/query-engine/src/{lib,browse,folder_snapshot}.rs` | Share rows between partitions, skip hidden rows |
| `crates/folder-index/src/recheck.rs` | New: `recheck_paths` |
| `crates/folder-index/src/lib.rs` | Share exclusion and document code |
| `crates/folder-index/tests/incremental.rs` | New: fallback tests and random comparison |
| `crates/ipc/src/{lib,indexing,work}.rs` | Path queue, `Patch` action, `WakeSignal` |
| `crates/daemon/src/lib.rs` | Targeted renames, larger queue, wake, exposed outcomes |
| `crates/ffinder-service-host/src/lib.rs` | Host tick routes paths and uses elapsed time |

---

### Task 1: Hide rows in a shared partition

**Files:** Modify `crates/query-engine/src/lib.rs`, `browse.rs`, `folder_snapshot.rs`, and `crates/ipc/src/indexing.rs:88`. Create `crates/query-engine/src/overlay.rs`.

- [ ] **Step 1: Write the failing tests** in a new `crates/query-engine/src/overlay.rs`:

```rust
//! Small edits layered over a folder's immutable partition.
use super::*;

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
        ];
        assert!(matches!(patch(&engine(), checks), FolderPatch::Unchanged));
    }

    #[test]
    fn doubtful_changes_need_a_scan() {
        let folder = |name: &str| Some(doc(0, name, ItemKind::Directory, 0));
        for (case, checks) in [
            ("folder created", vec![check("new", folder("new"))]),
            ("folder removed", vec![check("sub", None)]),
            ("folder became file", vec![check("sub", Some(file("sub", 1)))]),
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
    fn a_large_overlay_needs_a_scan() {
        let checks = (0..=MAX_OVERLAY_ROWS)
            .map(|i| {
                let name = format!("n{i}.txt");
                let document = Some(file(&name, 1));
                check(&name, document)
            })
            .collect();
        assert!(matches!(
            engine().patch_folder(SnapshotGeneration::new(2), "r", checks, usize::MAX),
            FolderPatch::NeedsScan
        ));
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
```

In `lib.rs`, below `mod folder_snapshot;`, add:

```rust
mod overlay;
pub use overlay::{FolderPatch, MAX_OVERLAY_ROWS, PathCheck};
```

- [ ] **Step 2: Run** `rustup run stable cargo test -p ffinder-query-engine overlay`. Expected: compile errors for the missing `PathCheck`, `FolderPatch` and `patch_folder`.

- [ ] **Step 3: Split the partition** in `lib.rs`:

```rust
/// An immutable, source-local index. Queries share it between generations.
#[derive(Debug)]
struct Partition {
    estimated_bytes: usize,
    provisional: bool,
    /// Visible files in path order.
    files: Vec<u32>,
    /// Sorted rows replaced or removed since the last full scan.
    hidden: Vec<u32>,
    rows: Arc<PartitionRows>,
}

#[derive(Debug)]
struct PartitionRows {
    documents: Vec<SearchDocument>,
    trigram_index: HashMap<String, Vec<u32>>,
    extension_index: HashMap<String, Vec<u32>>,
}
```

Apply these edits:

- Replace `part.documents`, `partition.documents`, `self.documents`, and the same forms of `trigram_index` and `extension_index`, with `.rows.` in between. Sites: `folder_id`, `replace_folder`, the evaluator, `Partition::file` and `browse_files` in `browse.rs`, `encode_folder` in `folder_snapshot.rs`.
- `Partition::build` and `restore_folder` construct:

```rust
Partition {
    estimated_bytes, // each site keeps its current expression
    provisional,     // false in build, true in restore_folder
    files: Partition::file_order(&documents),
    hidden: Vec::new(),
    rows: Arc::new(PartitionRows {
        documents,
        trigram_index,
        extension_index,
    }),
}
```

- Add to `impl Partition`:

```rust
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
```

- `QueryEngine::documents` becomes:

```rust
        self.partitions
            .iter()
            .flat_map(|part| part.visible().map(|(_, doc)| doc))
```

- Replace `folder_documents` with a count that is right for patched folders, and use it in `indexing.rs:88` as `engine.folder_row_count(id)?`:

```rust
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
```

- In `replace_folder`, the `Some(part)` arm becomes:

```rust
                !part.provisional
                    && part.hidden.is_empty()
                    && part.rows.documents == documents
                    && matches.next().is_none()
```

- In the evaluator, directly before `metrics.evaluated_documents += 1;`:

```rust
            if partition.is_hidden(index) {
                continue;
            }
```

- In `encode_folder`, extend the existing check: `if parts.next().is_some() || !part.hidden.is_empty() { return None; }`

- [ ] **Step 4: Implement the patch** in `overlay.rs`, above the tests:

```rust
use std::collections::{BTreeMap, HashSet};

/// Hidden and overlay rows allowed before a full scan has to merge them.
pub const MAX_OVERLAY_ROWS: usize = 4096;

/// The current state of one path on disk. `None` means nothing indexable.
#[derive(Clone, Debug)]
pub struct PathCheck {
    pub path: String,
    pub document: Option<SearchDocument>,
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

        let is_folder = |doc: &SearchDocument| doc.kind == ItemKind::Directory;
        let mut hidden = base.hidden.clone();
        let mut dropped = HashSet::new();
        let mut added = Vec::new();
        for (key, check) in wanted {
            let old = found.get(key.as_str()).copied();
            if old.is_some_and(|(_, _, doc)| *doc.path != *check.path)
                || old.is_some_and(|(_, _, doc)| is_folder(doc))
                    != check.document.as_ref().is_some_and(is_folder)
            {
                return FolderPatch::NeedsScan;
            }
            if let (Some((_, _, old)), Some(new)) = (old, &check.document)
                && old.kind == new.kind
                && old.size_bytes == new.size_bytes
                && old.modified_yyyymmdd == new.modified_yyyymmdd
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
            if let Some(mut document) = check.document {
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
        if hidden.len() + rows.len() > MAX_OVERLAY_ROWS {
            return FolderPatch::NeedsScan;
        }
        hidden.sort_unstable();

        let mut patched = Partition {
            estimated_bytes: base.estimated_bytes,
            provisional: false,
            files: base.files.clone(),
            hidden,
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
```

- [ ] **Step 5: Run** `rustup run stable cargo test -p ffinder-query-engine -p ffinder-ipc`. Expected: all pass.

- [ ] **Step 6: Commit** with `git add crates/query-engine crates/ipc` and subject `Layer small folder edits over immutable search partitions`.

---

### Task 2: Recheck paths with the scanner's rules

**Files:** Create `crates/folder-index/src/recheck.rs` and `crates/folder-index/tests/incremental.rs`. Modify `crates/folder-index/src/lib.rs`.

- [ ] **Step 1: Write the failing tests** in `tests/incremental.rs`. Add `tempfile = "3.27"` under `[dev-dependencies]` in `crates/folder-index/Cargo.toml`; the workspace already locks it.

```rust
use std::fs;
use std::path::{Path, PathBuf};

use ffinder_core_model::{ItemId, SnapshotGeneration};
use ffinder_folder_index::{
    FolderRootConfig, FolderRootId, FolderRule, FolderScanCancellation, FolderScanOptions,
    recheck_paths, scan_folder_root,
};
use ffinder_query_engine::{
    CancellationToken, FolderPatch, PageRequest, PathCheck, QueryEngine, evaluate_query,
    parse_query,
};

fn config(root: &Path) -> FolderRootConfig {
    FolderRootConfig::new(FolderRootId::new("r").unwrap(), root.to_path_buf())
}

fn recheck(config: &FolderRootConfig, paths: &[PathBuf]) -> Option<Vec<PathCheck>> {
    recheck_paths(
        config,
        &FolderScanOptions::default(),
        &FolderScanCancellation::new(),
        None,
        paths,
    )
}

#[test]
fn recheck_reports_disk_state_and_skips_excluded_ancestors() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir_all(root.join("Skip/deep")).unwrap();
    fs::write(root.join("Skip/deep/x.txt"), "x").unwrap();
    fs::write(root.join("here.txt"), "1234").unwrap();
    let config = config(root).with_exclude_rules(vec![FolderRule::name("Skip").unwrap()]);
    let checks = recheck(
        &config,
        &[
            root.to_path_buf(),
            root.join("Skip/deep/x.txt"),
            root.join("here.txt"),
            root.join("gone.txt"),
        ],
    )
    .unwrap();
    assert_eq!(checks.len(), 2);
    assert!(checks[0].path.ends_with("/here.txt"));
    let row = checks[0].document.as_ref().unwrap().result_row();
    assert_eq!(row.metadata().unwrap().size_bytes, 4);
    assert!(checks[1].document.is_none());
}

#[test]
fn doubtful_paths_and_roots_need_a_scan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::write(root.join("a.txt"), "a").unwrap();
    let plain = config(root);
    assert!(recheck(&plain, &[root.join("LONGFI~1.TXT")]).is_none());
    assert!(recheck(&plain, &[root.join("draft~.txt")]).is_some());
    assert!(recheck(&plain, &[PathBuf::from("Z:/elsewhere/a.txt")]).is_none());
    let included = config(root).with_include_rules(vec![FolderRule::suffix(".txt").unwrap()]);
    assert!(recheck(&included, &[root.join("a.txt")]).is_none());
    let missing = config(&root.join("missing"));
    assert!(recheck(&missing, &[root.join("missing/a.txt")]).is_none());
}

#[test]
fn cache_contents_are_never_rechecked() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    fs::create_dir(&cache).unwrap();
    fs::write(cache.join("r.ffidx"), "x").unwrap();
    let checks = recheck_paths(
        &config(dir.path()),
        &FolderScanOptions::default(),
        &FolderScanCancellation::new(),
        Some(&cache),
        &[cache.join("r.ffidx")],
    );
    assert!(checks.unwrap().is_empty());
}

type Row = (String, String, u64);

/// Search order may differ from a fresh scan. File list order may not.
fn view(engine: &QueryEngine) -> (Vec<Row>, Vec<String>) {
    let page = PageRequest::new(0, 10_000);
    let token = CancellationToken::new();
    let mut found = Vec::new();
    for query in ["ext:txt", "file1", "path:sub/", "type:folder", "-file2"] {
        let result = evaluate_query(engine, &parse_query(query).unwrap(), page, &token).unwrap();
        found.extend(result.rows().iter().map(|row| {
            (
                query.to_owned(),
                row.path().to_owned(),
                row.metadata().unwrap().size_bytes,
            )
        }));
    }
    found.sort();
    let files = engine.browse_files(page, &token).unwrap();
    (found, files.iter().map(|row| row.path().to_owned()).collect())
}

#[test]
fn random_file_edits_match_a_fresh_scan() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("sub")).unwrap();
    let config = config(root);
    let options = FolderScanOptions::default();
    let scan = |generation| {
        let report = scan_folder_root(&config, &options, &FolderScanCancellation::new()).unwrap();
        QueryEngine::build(SnapshotGeneration::new(generation), report.documents)
    };
    for i in 0..40 {
        fs::write(root.join(format!("file{i}.txt")), "x").unwrap();
    }
    let mut engine = scan(1);
    let mut seed = 0x2545_F491_4F6C_DD1D_u64;
    let mut random = move |bound: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % bound
    };
    let path = |random: &mut dyn FnMut(u64) -> u64| {
        let folder = if random(2) == 0 { "" } else { "sub/" };
        root.join(format!("{folder}file{}.txt", random(60)))
    };
    for round in 0..300 {
        let mut changed = vec![root.join("sub")];
        for _ in 0..=random(4) {
            let target = path(&mut random);
            match random(3) {
                0 => fs::write(&target, "y".repeat(random(50) as usize)).unwrap(),
                1 => drop(fs::remove_file(&target)),
                _ => {
                    let source = path(&mut random);
                    let _ = fs::rename(&source, &target);
                    changed.push(source);
                }
            }
            changed.push(target);
        }
        let checks = recheck(&config, &changed).unwrap();
        let generation = SnapshotGeneration::new(round + 2);
        match engine.patch_folder(generation, "r", checks, options.max_entries) {
            FolderPatch::Updated(next) => engine = next,
            FolderPatch::Unchanged => {}
            FolderPatch::NeedsScan => panic!("file edits must not need a scan, round {round}"),
        }
        assert_eq!(view(&engine), view(&scan(1)), "round {round}");
        let mut ids: Vec<ItemId> = engine.documents().map(|doc| doc.item_id()).collect();
        let total = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), total, "row IDs stay unique, round {round}");
    }
}
```

- [ ] **Step 2: Run** `rustup run stable cargo test -p ffinder-folder-index --test incremental`. Expected: unresolved import `recheck_paths`.

- [ ] **Step 3: Share the scanner code** in `lib.rs`. Add `mod recheck;` and `pub use recheck::recheck_paths;`. Move three pieces out of the scanner without changing behavior:

```rust
/// Fold exclusion text once per scan, not once per rule per file.
fn folded_exclusions(config: &FolderRootConfig) -> Vec<FolderRule> {
    let mut exclusions = config.exclude_rules.clone();
    if cfg!(windows) {
        for rule in &mut exclusions {
            let (FolderRule::Prefix(text)
            | FolderRule::Suffix(text)
            | FolderRule::Name(text)
            | FolderRule::Contains(text)) = rule;
            *text = text.to_lowercase();
        }
    }
    exclusions
}

fn is_excluded(exclusions: &[FolderRule], relative: &str, name: &str) -> bool {
    if exclusions.is_empty() {
        return false;
    }
    if cfg!(windows) {
        let relative = relative.to_lowercase();
        let name = name.to_lowercase();
        return exclusions
            .iter()
            .any(|rule| rule.matches(&relative, &name));
    }
    exclusions.iter().any(|rule| rule.matches(relative, name))
}

/// `None` when the modification time cannot be read.
fn document(
    item_id: ItemId,
    path: &Path,
    name: &str,
    kind: ItemKind,
    metadata: &fs::Metadata,
    source: &Arc<SearchResultSource>,
) -> Option<SearchDocument> {
    let date = DateTime::<Utc>::from(metadata.modified().ok()?);
    let yyyymmdd = date.year() as u32 * 10000 + date.month() * 100 + date.day();
    let size_bytes = if metadata.is_file() {
        metadata.len()
    } else {
        0
    };
    Some(SearchDocument::new_with_source(
        item_id,
        slash_path(path),
        name,
        kind,
        size_bytes,
        yyyymmdd,
        Arc::clone(source),
    ))
}

fn is_cache_directory(dir: &Path, cache: Option<&Path>) -> bool {
    cache.is_some_and(|cache| {
        dir == cache || (cfg!(windows) && dir.as_os_str().eq_ignore_ascii_case(cache.as_os_str()))
    })
}
```

In the scanner: use `exclusions: folded_exclusions(config)`, call `is_excluded(&self.exclusions, &relative, &name)` and delete the method, call `is_cache_directory(dir, self.cache_directory)`, and start `push_document` with:

```rust
        let id = ItemId::new(self.next_item_id);
        let Some(document) = document(id, path, name, kind, metadata, &self.source) else {
            self.limit_reached = true;
            return Ok(());
        };
```

- [ ] **Step 4: Implement** `src/recheck.rs`:

```rust
//! Reads single changed paths with the same rules as a full scan.
use super::*;
use ffinder_query_engine::PathCheck;

/// Windows may report either name of a file that also has a short name.
fn may_be_short_name(name: &str) -> bool {
    name.as_bytes()
        .windows(2)
        .any(|pair| pair[0] == b'~' && pair[1].is_ascii_digit())
}

/// Returns `None` when only a full scan gives a trustworthy answer.
#[must_use]
pub fn recheck_paths(
    config: &FolderRootConfig,
    options: &FolderScanOptions,
    cancellation: &FolderScanCancellation,
    cache_directory: Option<&Path>,
    paths: &[PathBuf],
) -> Option<Vec<PathCheck>> {
    // A new folder that no include rule matches is not indexed, so the index
    // cannot show that its contents still need a scan.
    if !config.include_rules.is_empty() {
        return None;
    }
    let exclusions = folded_exclusions(config);
    let source = Arc::new(SearchResultSource::folder_root(config.id.as_str()));
    let mut checks = Vec::new();
    'paths: for path in paths {
        cancellation.check().ok()?;
        let relative = path.strip_prefix(&config.root_path).ok()?;
        let depth = relative.components().count();
        if depth == 0 {
            continue;
        }
        if depth - 1 > options.max_depth {
            return None;
        }
        let mut current = config.root_path.clone();
        for component in relative.components() {
            let name = component.as_os_str().to_str()?;
            if may_be_short_name(name) {
                return None;
            }
            // `current` is still the parent. The scanner lists the cache
            // folder itself but never its contents.
            if is_cache_directory(&current, cache_directory) {
                continue 'paths;
            }
            current.push(name);
            let relative = relative_slash_path(&config.root_path, &current);
            if is_excluded(&exclusions, &relative, name) {
                continue 'paths;
            }
        }
        let name = path.file_name()?.to_str()?;
        let found = match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() => Some((ItemKind::Directory, metadata)),
            Ok(metadata) if metadata.is_file() => Some((ItemKind::File, metadata)),
            Ok(_) => None,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return None,
        };
        let document = match found {
            // The index assigns the real row ID.
            Some((kind, metadata)) => Some(document(
                ItemId::new(0),
                path,
                name,
                kind,
                &metadata,
                &source,
            )?),
            None => None,
        };
        checks.push(PathCheck {
            path: slash_path(path),
            document,
        });
    }
    // An unavailable root makes every path look deleted.
    config.root_path.is_dir().then_some(checks)
}
```

- [ ] **Step 5: Run** `rustup run stable cargo test -p ffinder-folder-index`. Expected: all pass, including the existing scan tests.

- [ ] **Step 6: Commit** with `git add crates/folder-index Cargo.lock` and subject `Recheck changed paths with the folder scanner's rules`.

---

### Task 3: Publish patches through the scan worker

**Files:** Modify `crates/ipc/src/lib.rs`, `indexing.rs`, `work.rs`.

- [ ] **Step 1: Write the failing tests** in `mod recovery_tests` in `indexing.rs`:

```rust
    fn patch(service: &ServiceCore, paths: Vec<PathBuf>) -> IpcResponse {
        let mut job = service.prepare_update("files", IndexAction::Patch).unwrap();
        job.paths = paths;
        service.finish_update("files", job.run(&FolderScanCancellation::new()))
    }

    #[test]
    fn patch_publishes_a_file_edit_without_scanning_or_rewriting_the_cache() {
        let (dir, cache, service) = setup();
        let docs = dir.path().join("docs");
        let status = service.folder_roots.borrow().clone();
        let cached = cache.read("files", 1_000_000).unwrap();
        let before = service.generation.borrow().unwrap();
        std::fs::rename(docs.join("file.txt"), docs.join("moved.txt")).unwrap();
        let response = patch(&service, vec![docs.join("file.txt"), docs.join("moved.txt")]);
        assert!(matches!(
            response,
            IpcResponse::FolderRootReconciled {
                indexed_entries: 1,
                ..
            }
        ));
        let published = service.generation.borrow().unwrap();
        assert!(published.get() > before.get());
        {
            let engine = service.query_engine.borrow();
            let mut rows = engine.as_ref().unwrap().documents();
            assert!(rows.next().unwrap().path().ends_with("/moved.txt"));
            assert!(rows.next().is_none());
        }
        assert!(service.pending_scans.borrow().is_empty());
        assert_eq!(*service.folder_roots.borrow(), status);
        assert_eq!(cache.read("files", 1_000_000).unwrap(), cached);

        patch(&service, vec![docs.join("moved.txt")]);
        assert_eq!(service.generation.borrow().unwrap(), published);
    }

    #[test]
    fn doubtful_or_outdated_patch_queues_a_full_scan() {
        let (dir, _cache, service) = setup();
        let docs = dir.path().join("docs");
        std::fs::create_dir(docs.join("new")).unwrap();
        patch(&service, vec![docs.join("new")]);
        assert_eq!(
            service.pending_scans.borrow_mut().pop_front().as_deref(),
            Some("files")
        );

        let mut job = service.prepare_update("files", IndexAction::Patch).unwrap();
        std::fs::write(docs.join("late.txt"), "x").unwrap();
        job.paths = vec![docs.join("late.txt")];
        let result = job.run(&FolderScanCancellation::new());
        service.run_update("files", IndexAction::Rebuild);
        service.finish_update("files", result);
        assert_eq!(service.pending_scans.borrow().front().unwrap(), "files");
    }

    #[test]
    fn path_queue_deduplicates_and_overflows_into_a_scan() {
        let (_dir, _cache, service) = setup();
        let path = |i: usize| PathBuf::from(format!("C:/x/{i}"));
        service.queue_folder_paths("files", vec![path(1), path(1), path(2)]);
        assert_eq!(service.pending_paths.borrow()["files"].len(), 2);
        service.queue_folder_paths("files", (0..=MAX_PENDING_PATHS).map(path).collect());
        assert!(service.pending_paths.borrow().is_empty());
        assert_eq!(service.pending_scans.borrow().len(), 1);
        service.queue_folder_paths("files", vec![path(3)]);
        assert!(service.pending_paths.borrow().is_empty());
    }
```

- [ ] **Step 2: Run** `rustup run stable cargo test -p ffinder-ipc recovery_tests`. Expected: compile errors for `IndexAction::Patch`, `paths`, `pending_paths`.

- [ ] **Step 3: Add the queue.** In `ServiceCore` add `pending_paths: RefCell<BTreeMap<String, Vec<PathBuf>>>,`, initialized with `RefCell::new(BTreeMap::new())`. Import `recheck_paths` from `ffinder_folder_index` and `FolderPatch` from `ffinder_query_engine` in `lib.rs`. In `indexing.rs`:

```rust
/// Changed paths held per folder before a full scan is cheaper and safer.
pub const MAX_PENDING_PATHS: usize = 1024;
```

```rust
    /// Queue changed paths for a recheck. A queued scan already covers them.
    pub fn queue_folder_paths(&self, id: &str, paths: Vec<PathBuf>) {
        if self.pending_scans.borrow().iter().any(|queued| queued == id) {
            return;
        }
        let mut pending = self.pending_paths.borrow_mut();
        let queued = pending.entry(id.to_owned()).or_default();
        for path in paths {
            if !queued.contains(&path) {
                queued.push(path);
            }
            if queued.len() > MAX_PENDING_PATHS {
                pending.remove(id);
                self.queue_folder_scan(id.to_owned());
                return;
            }
        }
    }
```

- [ ] **Step 4: Add the action.** Add `Patch` to `IndexAction` and `pub paths: Vec<PathBuf>` to `IndexJob`, set to `Vec::new()` in `prepare_update`. Add to `impl IndexJob`:

```rust
    /// `None` asks for a full scan.
    fn patch(&self, stop: &FolderScanCancellation) -> Option<Publication> {
        let id = self.config.id().as_str();
        let options = FolderScanOptions::default();
        let previous = self.previous.as_ref()?;
        let checks = recheck_paths(
            &self.config,
            &options,
            stop,
            self.cache.as_ref().map(|cache| cache.directory()),
            &self.paths,
        )?;
        let engine =
            match previous.patch_folder(self.generation, id, checks, options.max_entries) {
                FolderPatch::Unchanged => QueryEngine::clone(previous),
                FolderPatch::Updated(engine) if engine.within_budget() => engine,
                _ => return None,
            };
        Some(Publication {
            staged: None,
            complete: false,
            root: None,
            generation: self.generation,
            indexed_entries: engine.folder_row_count(id).unwrap_or(0),
            engine,
            action: IndexAction::Patch,
        })
    }
```

In `run`, after the `Restore` block:

```rust
        if self.action == IndexAction::Patch {
            // `finish_update` turns NotFound into a queued full scan.
            return self.patch(stop).ok_or_else(|| IpcResponse::Error {
                code: IpcErrorCode::NotFound,
                message: "Changes need a full folder scan.".into(),
            });
        }
```

In `finish_update`, directly after `let generation = engine.generation();`. This must come before the code that treats a missing `root` as a removal:

```rust
        if action == IndexAction::Patch {
            self.generation.replace(Some(generation));
            self.query_engine.replace(Some(Arc::new(engine)));
            let root = self
                .folder_roots
                .borrow()
                .iter()
                .find(|root| root.id == id)
                .cloned();
            return match root {
                Some(root) => IpcResponse::FolderRootReconciled {
                    root,
                    generation,
                    indexed_entries,
                },
                None => IpcResponse::Error {
                    code: IpcErrorCode::NotFound,
                    message: "folder root id was not found".into(),
                },
            };
        }
```

- [ ] **Step 5: Run patches from the worker** in `work.rs`. Add `patch: bool` to `Scan` and:

```rust
    /// A patch finishes in moments and is not reported as a scan.
    fn scanning(&self) -> bool {
        self.scan.as_ref().is_some_and(|scan| !scan.patch)
    }
```

Use `self.scanning()` for `job.scanning`, and add `&& !s.patch` to the condition that appends `" | scanning"`. In `poll`, replace the `pop_front` block and the `(action, reply)` match:

```rust
        // Scans go first: they cover their folder's paths and cannot be
        // starved by a steady stream of edits.
        let (id, paths) = if let Some(id) = service.pending_scans.borrow_mut().pop_front() {
            service.pending_paths.borrow_mut().remove(&id);
            (id, None)
        } else if let Some((id, paths)) = service.pending_paths.borrow_mut().pop_first() {
            (id, Some(paths))
        } else {
            return;
        };
        let patch = paths.is_some();
        let (action, reply) = if patch {
            (IndexAction::Patch, None)
        } else {
            let restoring = self.restore.remove(&id);
            match self.waiting.remove(&id) {
                None if restoring => (IndexAction::Restore, None),
                Some((action, reply)) => (action, Some(reply)),
                None => (IndexAction::Reconcile, None),
            }
        };
```

Make the `prepare_update` closure take `mut job`, add `job.paths = paths.unwrap_or_default();` as its first line, and set `patch` in the new `Scan`.

- [ ] **Step 6: Run** `rustup run stable cargo test -p ffinder-ipc`. Expected: all pass.

- [ ] **Step 7: Commit** with `git add crates/ipc` and subject `Publish file edits without rescanning the folder`.

---

### Task 4: Wake the serve loop

**Files:** Modify `crates/ipc/src/lib.rs`. Test in `crates/ipc/tests/named_pipe_transport.rs`.

- [ ] **Step 1: Write the failing test.** Import `WakeSignal`, and add `Duration`, `Instant` and `Arc` imports if missing:

```rust
#[cfg(windows)]
#[test]
fn wake_signal_runs_the_tick_before_its_interval() {
    let pipe = NamedPipeName::new(format!("ffinder-wake-{}", std::process::id())).unwrap();
    let stop = StopSignal::new().unwrap();
    let wake = WakeSignal::new().unwrap();
    let (server_stop, server_wake) = (stop.clone(), wake.clone());
    let (ticked, ticks) = std::sync::mpsc::channel();
    let server = std::thread::spawn(move || {
        let service = ServiceCore::new(ServiceState::ready(
            SnapshotGeneration::new(1),
            vec![],
            vec![],
        ));
        NamedPipeDevServer::serve_until_stopped_with_wake(
            &pipe,
            &service,
            &server_stop,
            Duration::from_secs(3600),
            &server_wake,
            &mut |_: &ServiceCore| ticked.send(()).unwrap(),
        )
        .unwrap();
    });
    for _ in 0..2 {
        wake.signal();
        wake.signal();
        ticks
            .recv_timeout(Duration::from_secs(10))
            .expect("wake runs the tick");
    }
    // Signals close together share one tick.
    assert!(ticks.recv_timeout(Duration::from_millis(600)).is_err());
    stop.signal();
    server.join().unwrap();
}
```

- [ ] **Step 2: Run** `rustup run stable cargo test -p ffinder-ipc --test named_pipe_transport wake_signal`. Expected: `WakeSignal` not found.

- [ ] **Step 3: Add the signal** after `StopSignal`:

```rust
/// Cloneable signal that asks the serve loop to run its tick early.
#[cfg(windows)]
#[derive(Clone)]
pub struct WakeSignal {
    event: Arc<OwnedEventHandle>,
}

#[cfg(windows)]
impl WakeSignal {
    pub fn new() -> Result<Self, PipeTransportError> {
        Ok(Self {
            event: Arc::new(OwnedEventHandle::new_auto_reset()?),
        })
    }

    pub fn signal(&self) {
        self.event.signal();
    }
}

#[cfg(not(windows))]
#[derive(Clone)]
pub struct WakeSignal;

#[cfg(not(windows))]
impl WakeSignal {
    pub fn new() -> Result<Self, PipeTransportError> {
        Err(PipeTransportError::new(
            PipeTransportErrorCode::UnsupportedPlatform,
            "named-pipe transport is only implemented on Windows",
        ))
    }

    pub fn signal(&self) {}
}
```

Replace the `ServeTick` alias:

```rust
/// Periodic tick for interruptible serving. A wake signal runs it early.
struct ServeTick<'a> {
    interval: Duration,
    tick: &'a mut dyn FnMut(&ServiceCore),
    wake: Option<&'a WakeSignal>,
}

/// Groups a burst of wake signals. Later signals do not extend the wait.
#[cfg(windows)]
const WAKE_DELAY: Duration = Duration::from_millis(200);
```

`serve_until_stopped_with_tick` passes `Some(ServeTick { interval: tick_interval, tick, wake: None })`. Add next to it:

```rust
    /// Like [`Self::serve_until_stopped_with_tick`], and also runs `tick`
    /// shortly after `wake` is signaled.
    pub fn serve_until_stopped_with_wake(
        pipe_name: &NamedPipeName,
        service: &ServiceCore,
        stop: &StopSignal,
        tick_interval: Duration,
        wake: &WakeSignal,
        tick: &mut dyn FnMut(&ServiceCore),
    ) -> Result<usize, PipeTransportError> {
        serve_until_stopped_platform(
            pipe_name,
            service,
            stop,
            Some(ServeTick {
                interval: tick_interval,
                tick,
                wake: Some(wake),
            }),
        )
    }
```

- [ ] **Step 4: Use it in `serve_until_stopped_platform`.** Replace the setup:

```rust
    let (tick_interval, mut tick, wake) = match tick {
        Some(tick) => (Some(tick.interval), Some(tick.tick), tick.wake),
        None => (None, None, None),
    };
    let mut work = work::Work::new(service)?;
    let mut last_tick = Instant::now();
    let mut wake_at: Option<Instant> = None;
    let mut run_tick_if_due = |last_tick: &mut Instant,
                               wake_at: &mut Option<Instant>,
                               service: &ServiceCore|
     -> bool {
        if let (Some(interval), Some(tick)) = (tick_interval, tick.as_mut())
            && (last_tick.elapsed() >= interval || wake_at.is_some_and(|at| Instant::now() >= at))
        {
            *wake_at = None;
            tick(service);
            *last_tick = Instant::now();
            return service.shutdown_requested();
        }
        false
    };
```

Pass `&mut wake_at` at both call sites. Replace the handle array, timeout and count:

```rust
            let handles = [
                stop.raw_handle(),
                connect_event.raw,
                work.search_done.raw,
                wake.map_or(null_mut(), |wake| wake.event.raw),
            ];
            // The last handle is only valid when a wake signal was supplied.
            let handle_count = if wake.is_some() { 4 } else { 3 };
```

```rust
                    Some(interval) => {
                        let mut remaining = interval.saturating_sub(last_tick.elapsed());
                        if let Some(at) = wake_at {
                            remaining =
                                remaining.min(at.saturating_duration_since(Instant::now()));
                        }
                        (remaining.as_millis() as u32).max(1)
                    }
```

Use `handle_count` in `WaitForMultipleObjects`, and update its safety comment to `every counted event outlives this wait`. Before the final error branch, change the shared branch to:

```rust
                } else if wait == pipe_sys::WAIT_TIMEOUT
                    || (pipe_sys::WAIT_OBJECT_0 + 2..=pipe_sys::WAIT_OBJECT_0 + 3).contains(&wait)
                {
                    if wait == pipe_sys::WAIT_OBJECT_0 + 3 {
                        wake_at.get_or_insert_with(|| Instant::now() + WAKE_DELAY);
                    }
```

- [ ] **Step 5: Run** `rustup run stable cargo test -p ffinder-ipc`. Expected: all pass.

- [ ] **Step 6: Commit** with `git add crates/ipc` and subject `Let watchers wake the serve loop`.

---

### Task 5: Route watcher events to patches

**Files:** Modify `crates/daemon/src/lib.rs`, `crates/ffinder-service-host/src/lib.rs`, `crates/daemon/tests/watch_event_coalescing.rs`, `crates/daemon/tests/folder_watch_runtime.rs:424`, `crates/ffinder-service-host/tests/autonomous_runtime.rs`.

- [ ] **Step 1: Write the failing tests.** Replace `a_rename_is_ambiguous_and_forces_a_full_reconcile`:

```rust
#[test]
fn both_names_of_a_rename_are_targeted() {
    let renamed = |path| event("docs-root", FolderRootWatchEventKind::Renamed, path);
    let outcomes = coalesce_folder_watch_events(
        vec![renamed("D:/docs/old.txt"), renamed("D:/docs/new.txt")],
        &roots(),
    );
    let [RootWatchOutcome::Targeted { changes, .. }] = &outcomes[..] else {
        panic!("expected one targeted outcome, got {outcomes:?}");
    };
    assert_eq!(changes.len(), 2);
}
```

Add to `autonomous_runtime.rs`:

```rust
#[cfg(windows)]
#[test]
fn a_file_edit_is_published_by_the_wake_signal_without_a_full_scan() {
    use ffinder_daemon::{FolderReconciliationTickLimits, FolderWatcherPollLimits};
    use ffinder_service_host::FolderRuntimeTickLimits;

    let base = tempfile::tempdir().unwrap();
    let root = base.path().join("root");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("first.txt"), "1").unwrap();
    let roots = base.path().join("roots");
    std::fs::write(
        &roots,
        format!(
            "ffinder-folder-roots-v1\nroot\tedits\t{}\nend\n",
            root.display()
        ),
    )
    .unwrap();
    let name = format!("ffinder-patch-test-{}", std::process::id());
    let pipe = NamedPipeName::new(&name).unwrap();
    let config = ServiceHostConfig::from_args([
        "host",
        "--pipe",
        &name,
        "--folder-root-config",
        roots.to_str().unwrap(),
    ])
    .unwrap();
    // No tick or scheduled scan is due during this test.
    let limits = AutonomousLimits::new(
        Duration::from_secs(60),
        FolderRuntimeTickLimits::new(
            FolderWatcherPollLimits::new(1024),
            FolderReconciliationTickLimits::new(8),
        ),
        10_000,
    );
    let stop = StopSignal::new().unwrap();
    let signal = stop.clone();
    let server = std::thread::spawn(move || {
        run_service_host_autonomous(config, ShutdownPolicy::Deny, &signal, limits).unwrap()
    });
    let send = |request| {
        NamedPipeTransport::send_request(&pipe, ClientIdentity::service(), request).unwrap()
    };
    let visible = |query: &str| {
        let IpcResponse::Search { rows, .. } = send(IpcRequest::Search(SearchRequest {
            query: query.to_owned(),
            page: PageSpec {
                offset: 0,
                limit: 10,
            },
            cancellation_id: None,
        })) else {
            panic!("expected search results")
        };
        !rows.is_empty()
    };
    let wait_until = |what: &str, done: &mut dyn FnMut() -> bool| {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < deadline, "timed out: {what}");
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    let detail = || {
        let IpcResponse::FolderRoots { roots } = send(IpcRequest::FolderRoots) else {
            panic!("expected roots")
        };
        roots[0].detail.clone().unwrap_or_default()
    };
    let idle = || {
        let detail = detail();
        detail.contains("last complete scan") && !detail.contains("| scan")
    };

    wait_until("first scan", &mut || visible("first") && idle());
    // The first wake also collects the watcher's Online event, which asks for
    // one catch-up scan. Get past it before measuring.
    std::thread::sleep(Duration::from_millis(500));
    std::fs::write(root.join("second.txt"), "2").unwrap();
    wait_until("catch-up scan", &mut || visible("second") && idle());

    let scanned = detail();
    std::fs::rename(root.join("second.txt"), root.join("third.txt")).unwrap();
    wait_until("rename", &mut || visible("third") && !visible("second"));
    assert_eq!(detail(), scanned, "a file edit must not start a full scan");

    std::fs::create_dir(root.join("folder")).unwrap();
    wait_until("folder scan", &mut || visible("folder type:folder") && idle());
    assert_ne!(detail(), scanned, "a new folder falls back to a full scan");

    stop.signal();
    server.join().unwrap();
}
```

- [ ] **Step 2: Run** `rustup run stable cargo test -p ffinder-daemon --test watch_event_coalescing` and `rustup run stable cargo test -p ffinder-service-host --test autonomous_runtime wake_signal`. Expected: the rename test reports `FullReconcile`, and the host test times out at `catch-up scan`.

- [ ] **Step 3: Change the daemon.**

- Delete `FullReconcileReason::RenameAmbiguity` with its two match arms. In `escalating_reason`, move `Renamed` into the `=> None` group.
- Set `THREADED_WATCHER_DEFAULT_DRAIN` to `1024`.
- Split the poll out of `dispatch_folder_watcher_poll_once` so the host can route outcomes itself:

```rust
/// Drains one poll and reduces it to one outcome per root.
pub fn poll_root_outcomes<R>(
    runtime: &mut R,
    service: &ServiceCore,
    limits: FolderWatcherPollLimits,
) -> Result<(usize, Vec<RootWatchOutcome>), FolderWatcherPollError>
where
    R: FolderWatcherRuntime,
{
    if limits.max_events_per_poll() == 0 {
        return Err(FolderWatcherPollError::InvalidLimit {
            name: "max_events_per_poll",
            value: limits.max_events_per_poll(),
        });
    }
    let mut events = runtime.poll_once();
    let events_polled = events.len();
    events.retain(|event| !service.is_health_file(event.path()));

    // Beyond the limit the batch is truncated, so we know changes were lost.
    // Recover by re-scanning each affected root rather than reporting an
    // error and leaving those roots claiming to be fresh.
    let outcomes = if events_polled > limits.max_events_per_poll() {
        missed_event_outcomes(&events)
    } else {
        coalesce_folder_watch_events(events, &service.folder_root_paths())
    };
    Ok((events_polled, outcomes))
}
```

`dispatch_folder_watcher_poll_once` keeps its signature. Its body becomes:

```rust
    let (events_polled, outcomes) = poll_root_outcomes(runtime, service, limits)?;
    let responses = outcomes
        .into_iter()
        .flat_map(|outcome| dispatch_root_outcome(service, &identity, outcome))
        .collect();
    Ok(FolderWatcherPollReport {
        events_polled,
        responses,
    })
```

- Make `dispatch_root_outcome` `pub`.
- Import `WakeSignal`. Change the constructor to `start_background(id: String, path: PathBuf, wake: Option<WakeSignal>)`. Pass `wake` through `spawn_worker` and `run_threaded_watcher_loop` as a new last parameter; `start_for_roots` passes `None`. After each of the three `enqueue_watcher_events` calls in those two functions, once the queue lock is released, add:

```rust
if let Some(wake) = &wake {
    wake.signal();
}
```

- In `folder_watch_runtime.rs:424` pass `None` as the third argument.

- [ ] **Step 4: Change the host.** Import `RootWatchOutcome`, `dispatch_root_outcome`, `poll_root_outcomes` and `WakeSignal`. In `AutonomousLimits::production`, use `FolderWatcherPollLimits::new(1024)`. In `run_service_host_autonomous`, before starting watchers:

```rust
    let wake = WakeSignal::new().map_err(ServiceHostError::Transport)?;
```

Give `start_root_watcher` a `wake: &WakeSignal` parameter, pass it at all three calls, and use `start_background(id.clone(), path.clone(), Some(wake.clone()))`. Replace the tick counter:

```rust
    // Wake signals run extra ticks, so schedules follow elapsed time.
    let started = Instant::now();
    let tick_length = limits.tick_interval().as_millis().max(1);
    let mut tick = |service: &ServiceCore| {
        let tick_index = (started.elapsed().as_millis() / tick_length) as u64;
```

Replace the watcher loop:

```rust
        for watcher in watchers.values_mut() {
            let Ok((_, outcomes)) =
                poll_root_outcomes(watcher, service, limits.tick_limits().watcher())
            else {
                continue;
            };
            for outcome in outcomes {
                if let RootWatchOutcome::Targeted { root_id, changes } = outcome {
                    let paths = changes.iter().map(|change| change.path().clone()).collect();
                    service.queue_folder_paths(&root_id, paths);
                    continue;
                }
                for response in dispatch_root_outcome(service, &ClientIdentity::service(), outcome)
                {
                    if let IpcResponse::FolderRootChanged { root } = response
                        && root.freshness == ffinder_ipc::FolderRootFreshness::Stale
                    {
                        scheduler.request_scan(&root.id, tick_index);
                    }
                }
            }
        }
```

Call `serve_until_stopped_with_wake`, passing `&wake` before `&mut tick`.

- [ ] **Step 5: Run** `rustup run stable cargo test -p ffinder-daemon -p ffinder-service-host`. Expected: all pass. Run the new host test ten times to check for flakiness.

- [ ] **Step 6: Commit** with `git add crates/daemon crates/ffinder-service-host` and subject `Send watcher file edits to incremental updates`.

---

### Task 6: Measure, document, verify

- [ ] **Step 1: Measure** with `rustup run stable cargo test --release -p ffinder-service-host --test folder_baseline -- --ignored --nocapture`. Expected: `rename_visible_ms` below 500 and `warm_p95_us` still near 251. If the target is missed, find the cause before continuing. Do not change the target.

- [ ] **Step 2: Update the docs.**
  - `docs/20_folder_indexing_fallback.md` and `docs/26_known_limitations.md` (lines 14 and 15): file edits update single rows; list the fallbacks from spec section 5 and the limits from section 6; remove the ambiguous-rename statement.
  - `docs/34_v1_baseline_results.md`: add the measured before and after values.
  - `docs/39_index_scalability_and_persistence.md` (line 59) and `project-progress/Progress.md`: remove per-file incremental updates from the open work, and note that folder changes still scan.

- [ ] **Step 3: Run** `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/verify-rust.ps1`. Expected: exit code 0.

- [ ] **Step 4: Run** `powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/test-release-packaging.ps1`, because packaged docs changed. Expected: exit code 0. If WiX is missing, report that instead of skipping silently.

- [ ] **Step 5: Commit** with subject `Record incremental update results and limits`.
