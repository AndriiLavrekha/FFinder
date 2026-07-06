use ffinder_winfs_usn::{
    DriveRoot, DriveRootError, DriveType, FilesystemKind, FilesystemMetadata, NtfsCandidate,
    UsnFileIdentityKind, UsnVolumeCandidate, VolumeCandidateRejection, VolumeDiscoveryError,
    Win32Operation,
};

#[cfg(windows)]
use ffinder_winfs_usn::discover_drive_roots;

#[test]
fn drive_root_accepts_uppercase_drive_letter_with_trailing_backslash() {
    let root = DriveRoot::new(r"C:\").unwrap();

    assert_eq!(root.as_str(), r"C:\");
    assert_eq!(root.drive_letter(), 'C');
}

#[test]
fn drive_root_normalizes_lowercase_drive_letter_and_missing_backslash() {
    let root = DriveRoot::new("d:").unwrap();

    assert_eq!(root.as_str(), r"D:\");
    assert_eq!(root.drive_letter(), 'D');
}

#[test]
fn drive_root_rejects_non_drive_letter_paths() {
    assert_eq!(
        DriveRoot::new(r"\\server\share").unwrap_err(),
        DriveRootError
    );
    assert_eq!(DriveRoot::new(r"C:\Temp").unwrap_err(), DriveRootError);
    assert_eq!(DriveRoot::new("1:").unwrap_err(), DriveRootError);
}

#[test]
fn drive_type_maps_win32_codes_to_project_owned_values() {
    assert_eq!(DriveType::from_win32_code(0), DriveType::Unknown);
    assert_eq!(DriveType::from_win32_code(1), DriveType::NoRootDir);
    assert_eq!(DriveType::from_win32_code(2), DriveType::Removable);
    assert_eq!(DriveType::from_win32_code(3), DriveType::Fixed);
    assert_eq!(DriveType::from_win32_code(4), DriveType::Remote);
    assert_eq!(DriveType::from_win32_code(5), DriveType::Cdrom);
    assert_eq!(DriveType::from_win32_code(6), DriveType::Ramdisk);
    assert_eq!(DriveType::from_win32_code(99), DriveType::Unknown);
}

#[test]
fn only_fixed_ntfs_roots_become_phase01_candidates() {
    let root = DriveRoot::new(r"C:\").unwrap();
    let ntfs = FilesystemMetadata::new(42, 255, 0x0200_0000, "ntfs");
    let candidate = NtfsCandidate::from_parts(root.clone(), DriveType::Fixed, ntfs).unwrap();

    assert_eq!(candidate.root, root);
    assert_eq!(candidate.drive_type, DriveType::Fixed);
    assert_eq!(candidate.filesystem.name(), "NTFS");
    assert!(candidate.filesystem.supports_usn_journal());
}

#[test]
fn fixed_ntfs_and_refs_roots_report_usn_identity_capabilities() {
    let root = DriveRoot::new(r"C:\").unwrap();
    let ntfs = FilesystemMetadata::new(42, 255, 0x0200_0000, "ntfs");
    let refs = FilesystemMetadata::new(43, 255, 0x0200_0000, "ReFS");

    assert_eq!(ntfs.kind(), FilesystemKind::Ntfs);
    assert_eq!(refs.kind(), FilesystemKind::Refs);
    assert_eq!(
        ntfs.usn_file_identity_kind(),
        Some(UsnFileIdentityKind::Ntfs64)
    );
    assert_eq!(
        refs.usn_file_identity_kind(),
        Some(UsnFileIdentityKind::Refs128)
    );

    let ntfs_candidate =
        UsnVolumeCandidate::from_parts(root.clone(), DriveType::Fixed, ntfs).unwrap();
    let refs_candidate = UsnVolumeCandidate::from_parts(root, DriveType::Fixed, refs).unwrap();

    assert_eq!(
        ntfs_candidate.file_identity_kind,
        UsnFileIdentityKind::Ntfs64
    );
    assert_eq!(
        refs_candidate.file_identity_kind,
        UsnFileIdentityKind::Refs128
    );
}

#[test]
fn refs_without_usn_support_is_rejected_before_journal_work() {
    let root = DriveRoot::new(r"R:\").unwrap();
    let refs_without_usn = FilesystemMetadata::new(43, 255, 0, "ReFS");

    assert_eq!(
        UsnVolumeCandidate::from_parts(root, DriveType::Fixed, refs_without_usn).unwrap_err(),
        VolumeCandidateRejection::MissingUsnJournalSupport("REFS".to_string())
    );
}

#[test]
fn non_fixed_or_non_ntfs_roots_are_rejected_before_journal_work() {
    let root = DriveRoot::new(r"E:\").unwrap();
    let ntfs = FilesystemMetadata::new(1, 255, 0, "NTFS");
    let exfat = FilesystemMetadata::new(2, 255, 0, "exFAT");

    assert_eq!(
        NtfsCandidate::from_parts(root.clone(), DriveType::Remote, ntfs).unwrap_err(),
        VolumeCandidateRejection::SkippedDriveType(DriveType::Remote)
    );
    assert_eq!(
        NtfsCandidate::from_parts(root, DriveType::Fixed, exfat).unwrap_err(),
        VolumeCandidateRejection::UnsupportedFilesystem("EXFAT".to_string())
    );
}

#[test]
fn win32_errors_preserve_operation_and_code_without_raw_buffers() {
    let error = VolumeDiscoveryError::from_win32(Win32Operation::GetVolumeInformation, 21);

    assert_eq!(
        error,
        VolumeDiscoveryError::OfflineOrNotReady {
            operation: Win32Operation::GetVolumeInformation,
            code: 21
        }
    );
}

#[cfg(not(windows))]
#[test]
fn discovery_reports_unsupported_platform_outside_windows() {
    assert_eq!(
        ffinder_winfs_usn::discover_drive_roots().unwrap_err(),
        VolumeDiscoveryError::UnsupportedPlatform
    );
}

#[cfg(windows)]
#[test]
#[ignore = "local Windows smoke test; does not require elevation or assume NTFS"]
fn smoke_discovers_drive_letter_roots_on_windows() {
    let roots = discover_drive_roots().unwrap();

    assert!(roots.iter().all(|root| root.as_str().ends_with(r":\")));
}
