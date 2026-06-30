use ffinder_core_model::FileKey;
use ffinder_winfs_usn::{PathEntry, PathReconstructionError, PathTable};

#[test]
fn reconstructs_absolute_path_from_parent_chain() {
    let root = FileKey::Ntfs64(5);
    let mut table = PathTable::new(root);
    table.insert(PathEntry::new(FileKey::Ntfs64(10), root, "Users"));
    table.insert(PathEntry::new(
        FileKey::Ntfs64(11),
        FileKey::Ntfs64(10),
        "alice",
    ));
    table.insert(PathEntry::new(
        FileKey::Ntfs64(12),
        FileKey::Ntfs64(11),
        "notes.txt",
    ));

    assert_eq!(
        table
            .reconstruct_absolute_path("C:", FileKey::Ntfs64(12))
            .unwrap(),
        r"C:\Users\alice\notes.txt"
    );
}

#[test]
fn reconstructs_volume_root() {
    let root = FileKey::Ntfs64(5);
    let table = PathTable::new(root);

    assert_eq!(table.reconstruct_absolute_path("C:", root).unwrap(), r"C:\");
}

#[test]
fn reports_missing_parent_without_panicking() {
    let root = FileKey::Ntfs64(5);
    let mut table = PathTable::new(root);
    table.insert(PathEntry::new(
        FileKey::Ntfs64(12),
        FileKey::Ntfs64(11),
        "notes.txt",
    ));

    assert_eq!(
        table
            .reconstruct_absolute_path("C:", FileKey::Ntfs64(12))
            .unwrap_err(),
        PathReconstructionError::MissingEntry(FileKey::Ntfs64(11))
    );
}

#[test]
fn reports_parent_cycle_without_panicking() {
    let root = FileKey::Ntfs64(5);
    let mut table = PathTable::new(root);
    table.insert(PathEntry::new(
        FileKey::Ntfs64(10),
        FileKey::Ntfs64(11),
        "loop-a",
    ));
    table.insert(PathEntry::new(
        FileKey::Ntfs64(11),
        FileKey::Ntfs64(10),
        "loop-b",
    ));

    assert_eq!(
        table
            .reconstruct_absolute_path("C:", FileKey::Ntfs64(10))
            .unwrap_err(),
        PathReconstructionError::Cycle(FileKey::Ntfs64(10))
    );
}
