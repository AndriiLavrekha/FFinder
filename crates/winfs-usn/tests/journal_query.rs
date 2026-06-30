use ffinder_winfs_usn::{DriveRoot, UsnJournalMetadata, VolumeDiscoveryError, Win32Operation};

#[cfg(windows)]
use ffinder_winfs_usn::{discover_ntfs_candidates, open_volume_handle, query_usn_journal};

#[test]
fn drive_root_converts_to_volume_handle_path_without_trailing_backslash() {
    let root = DriveRoot::new(r"c:\").unwrap();
    let handle_path = root.volume_handle_path();

    assert_eq!(handle_path.as_str(), r"\\.\C:");
}

#[test]
fn journal_metadata_is_project_owned_and_exposes_snapshot_boundary() {
    let metadata = UsnJournalMetadata::new(10, 20, 30, 40, 50, 60, 70);

    assert_eq!(metadata.journal_id, 10);
    assert_eq!(metadata.first_usn, 20);
    assert_eq!(metadata.next_usn, 30);
    assert_eq!(metadata.lowest_valid_usn, 40);
    assert_eq!(metadata.max_usn, 50);
    assert_eq!(metadata.maximum_size, 60);
    assert_eq!(metadata.allocation_delta, 70);
    assert_eq!(metadata.snapshot_high_usn(), 30);
}

#[test]
fn journal_win32_errors_map_to_stable_project_categories() {
    assert_eq!(
        VolumeDiscoveryError::from_win32(Win32Operation::OpenVolumeHandle, 6),
        VolumeDiscoveryError::InvalidHandle {
            operation: Win32Operation::OpenVolumeHandle,
            code: 6
        }
    );
    assert_eq!(
        VolumeDiscoveryError::from_win32(Win32Operation::QueryUsnJournal, 1314),
        VolumeDiscoveryError::AccessDenied {
            operation: Win32Operation::QueryUsnJournal,
            code: 1314
        }
    );
    assert_eq!(
        VolumeDiscoveryError::from_win32(Win32Operation::QueryUsnJournal, 1179),
        VolumeDiscoveryError::JournalUnavailable {
            operation: Win32Operation::QueryUsnJournal,
            code: 1179
        }
    );
}

#[cfg(windows)]
#[test]
#[ignore = "manual/elevated Windows smoke test; requires an accessible NTFS candidate"]
fn smoke_queries_usn_journal_metadata_for_first_ntfs_candidate() {
    let Some(candidate) = discover_ntfs_candidates().unwrap().into_iter().next() else {
        return;
    };

    let handle = open_volume_handle(&candidate.root).unwrap();
    let metadata = query_usn_journal(&handle).unwrap();

    assert!(metadata.journal_id > 0);
    assert!(metadata.next_usn >= metadata.first_usn);
    assert!(metadata.max_usn >= metadata.next_usn);
}
