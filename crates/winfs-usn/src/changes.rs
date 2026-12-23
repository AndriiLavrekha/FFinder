//! Finds folders whose contents changed since an earlier position in the
//! change journal. Works without administrator rights, see ADR 0009.
use super::*;
use std::path::{Path, PathBuf};

/// More changed folders than this are left to a full scan.
const MAX_FOLDERS: usize = 50_000;

/// A place in the change journal of one volume.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct JournalPosition {
    pub journal_id: u64,
    pub usn: i64,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct JournalChanges {
    pub position: JournalPosition,
    /// Folders with a new, changed, renamed or missing direct child.
    pub parents: Vec<PathBuf>,
    /// Folders that were created or moved. Everything inside may be new.
    pub moved: Vec<PathBuf>,
}

/// The end of the journal, or `None` if the volume has none.
#[must_use]
pub fn journal_position(root: &Path) -> Option<JournalPosition> {
    let journal = query_usn_journal(&volume::open_volume_root(root)?).ok()?;
    Some(JournalPosition {
        journal_id: journal.journal_id,
        usn: journal.next_usn,
    })
}

/// Folders inside `root` that changed since `since`. `None` if the journal no
/// longer covers that time or cannot be read.
#[must_use]
pub fn changes_since(root: &Path, since: JournalPosition) -> Option<JournalChanges> {
    let volume = volume::open_volume_root(root)?;
    let journal = query_usn_journal(&volume).ok()?;
    if journal.journal_id != since.journal_id
        || !(journal.first_usn..=journal.next_usn).contains(&since.usn)
    {
        return None;
    }
    let mut options = UsnJournalReadOptions::from_start_usn(&journal, since.usn)
        .with_output_buffer_size(1024 * 1024);
    options.reason_mask = USN_METADATA_REASON_MASK | USN_NAME_REASON_MASK;
    let (mut parents, mut moved) = (HashSet::new(), HashSet::new());
    while options.start_usn < journal.next_usn {
        let batch = volume::read_unprivileged_journal_batch(&volume, &options).ok()?;
        for record in batch.records {
            let is_folder = record.file_attributes & FILE_ATTRIBUTE_DIRECTORY != 0;
            if is_folder && record.reason & USN_ARRIVAL_REASON_MASK != 0 {
                moved.insert(record.file_key);
            }
            parents.insert(record.parent_key);
        }
        if parents.len() + moved.len() > MAX_FOLDERS {
            return None;
        }
        if batch.next_usn <= options.start_usn {
            break;
        }
        options = options.continue_from(batch.next_usn);
    }
    let real_root = volume::final_path(root)?;
    let resolve = |keys: HashSet<FileKey>| {
        // A missing folder also changed its own parent, which is listed too.
        // The scanner cannot read a folder that denies access either.
        let paths = keys
            .into_iter()
            .filter_map(|key| volume::path_by_id(&volume, key));
        let mut paths: Vec<_> = paths
            .filter_map(|path| Some(root.join(path.strip_prefix(&real_root).ok()?)))
            .collect();
        paths.sort_unstable();
        paths
    };
    Some(JournalChanges {
        position: JournalPosition {
            usn: options.start_usn,
            ..since
        },
        parents: resolve(parents),
        moved: resolve(moved),
    })
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn journal_names_changed_and_moved_folders_without_administrator_rights() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("root");
        for folder in ["same", "edit", "gone/deep", "old"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        fs::write(root.join("same/a.txt"), "a").unwrap();
        fs::write(root.join("old/a.txt"), "a").unwrap();
        let Some(start) = journal_position(&root) else {
            eprintln!("skipped: this volume has no change journal");
            return;
        };
        fs::write(root.join("edit/new.txt"), "a").unwrap();
        fs::remove_dir_all(root.join("gone")).unwrap();
        fs::rename(root.join("old"), root.join("renamed")).unwrap();
        fs::write(dir.path().join("outside.txt"), "a").unwrap();
        let changes = changes_since(&root, start).unwrap();
        assert_eq!(changes.parents, [root.clone(), root.join("edit")]);
        assert_eq!(changes.moved, [root.join("renamed")]);
        assert!(changes.position.usn > start.usn);

        let quiet = changes_since(&root, changes.position).unwrap();
        assert!(quiet.parents.is_empty() && quiet.moved.is_empty());
        let other = JournalPosition {
            journal_id: start.journal_id ^ 1,
            ..start
        };
        assert_eq!(changes_since(&root, other), None);
        let expired = JournalPosition { usn: -1, ..start };
        assert_eq!(changes_since(&root, expired), None);
    }
}
