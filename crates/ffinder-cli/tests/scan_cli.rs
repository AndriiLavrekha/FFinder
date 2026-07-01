use ffinder_cli::{CliCommand, CliError, ScanSnapshot, parse_args, run_with};
use ffinder_core_model::FileKey;
use ffinder_winfs_usn::{
    BoundedUsnEnumeration, DriveRoot, UsnEnumerationLimits, UsnJournalMetadata, UsnRecord,
    UsnRecordVersion,
};

const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

fn record(key: u64, parent: u64, name: &str) -> UsnRecord {
    record_with_attributes(key, parent, name, 0)
}

fn record_with_attributes(key: u64, parent: u64, name: &str, file_attributes: u32) -> UsnRecord {
    UsnRecord {
        version: UsnRecordVersion::V2,
        file_key: FileKey::Ntfs64(key),
        parent_key: FileKey::Ntfs64(parent),
        usn: key as i64,
        reason: 0,
        file_attributes,
        name: name.to_string(),
    }
}

fn snapshot(
    limits: UsnEnumerationLimits,
    batches_processed: usize,
    has_more_data: bool,
    limit_reached: bool,
    records: Vec<UsnRecord>,
) -> ScanSnapshot {
    ScanSnapshot {
        filesystem_name: "NTFS".to_string(),
        supports_usn_journal_flag: true,
        journal: UsnJournalMetadata::new(7, 8, 9, 10, 11, 12, 13),
        limits,
        enumeration: BoundedUsnEnumeration {
            batches_processed,
            continuation_file_reference_number: 42,
            records,
            has_more_data,
            limit_reached,
        },
    }
}

#[test]
fn parses_scan_command_with_normalized_drive_root() {
    let command = parse_args(["ffinder", "scan", "c:"]).unwrap();

    assert_eq!(
        command,
        CliCommand::Scan {
            root: DriveRoot::new("C:\\").unwrap(),
        }
    );
}

#[test]
fn rejects_scan_command_without_drive_root() {
    let err = parse_args(["ffinder", "scan"]).unwrap_err();

    assert_eq!(err.exit_code(), 2);
    assert!(err.message().contains("usage: ffinder scan <drive-root>"));
}

#[test]
fn formats_bounded_multi_batch_scan_report_and_counts_reconstructed_paths() {
    let outcome = run_with(["ffinder", "scan", "C:\\"], |_| {
        Ok(snapshot(
            UsnEnumerationLimits::new(4),
            4,
            true,
            true,
            vec![
                record(10, 5, "Users"),
                record(11, 10, "notes.txt"),
                record(12, 99, "orphan.txt"),
            ],
        ))
    });

    assert_eq!(outcome.exit_code, 0);
    assert!(outcome.stderr.is_empty());
    assert!(outcome.stdout.contains("status=ok\n"));
    assert!(outcome.stdout.contains("command=scan\n"));
    assert!(outcome.stdout.contains("root=C:\\\n"));
    assert!(
        outcome
            .stdout
            .contains("mode=phase01-bounded-multi-batch\n")
    );
    assert!(outcome.stdout.contains("filesystem=NTFS\n"));
    assert!(outcome.stdout.contains("journal_next_usn=9\n"));
    assert!(outcome.stdout.contains("max_batches=4\n"));
    assert!(outcome.stdout.contains("batches_processed=4\n"));
    assert!(outcome.stdout.contains("records=3\n"));
    assert!(
        outcome
            .stdout
            .contains("continuation_file_reference_number=42\n")
    );
    assert!(outcome.stdout.contains("has_more_data=true\n"));
    assert!(outcome.stdout.contains("limit_reached=true\n"));
    assert!(outcome.stdout.contains("path_entries=3\n"));
    assert!(outcome.stdout.contains("paths_resolved=2\n"));
    assert!(outcome.stdout.contains("paths_unresolved=1\n"));
    assert!(
        outcome
            .stdout
            .contains("notice=bounded Phase 01 enumeration only; not production indexing\n")
    );
}

#[test]
fn resolves_paths_when_ntfs_root_reference_includes_sequence_number() {
    let root = 0x0001_0000_0000_0005;
    let users = 0x0001_0000_0000_0010;
    let notes = 0x0001_0000_0000_0011;

    let outcome = run_with(["ffinder", "scan", "C:\\"], |_| {
        Ok(snapshot(
            UsnEnumerationLimits::new(4),
            1,
            false,
            false,
            vec![
                record(users, root, "Users"),
                record(notes, users, "notes.txt"),
            ],
        ))
    });

    assert_eq!(outcome.exit_code, 0);
    assert!(outcome.stdout.contains("records=2\n"));
    assert!(outcome.stdout.contains("paths_resolved=2\n"));
    assert!(outcome.stdout.contains("paths_unresolved=0\n"));
}

#[test]
fn reports_file_and_directory_counts_from_record_attributes() {
    let outcome = run_with(["ffinder", "scan", "C:\\"], |_| {
        Ok(snapshot(
            UsnEnumerationLimits::new(4),
            1,
            false,
            false,
            vec![
                record_with_attributes(10, 5, "Users", FILE_ATTRIBUTE_DIRECTORY),
                record(11, 10, "notes.txt"),
                record(12, 10, "photo.jpg"),
            ],
        ))
    });

    assert_eq!(outcome.exit_code, 0);
    assert!(outcome.stdout.contains("records=3\n"));
    assert!(outcome.stdout.contains("directories=1\n"));
    assert!(outcome.stdout.contains("files=2\n"));
}

#[test]
fn reports_one_batch_mode_when_limit_is_one_batch() {
    let outcome = run_with(["ffinder", "scan", "C:\\"], |_| {
        Ok(snapshot(
            UsnEnumerationLimits::new(1),
            1,
            false,
            false,
            vec![record(10, 5, "Users")],
        ))
    });

    assert_eq!(outcome.exit_code, 0);
    assert!(outcome.stdout.contains("mode=phase01-one-batch\n"));
    assert!(outcome.stdout.contains("max_batches=1\n"));
    assert!(outcome.stdout.contains("batches_processed=1\n"));
    assert!(outcome.stdout.contains("has_more_data=false\n"));
    assert!(outcome.stdout.contains("limit_reached=false\n"));
}

#[test]
fn returns_clear_error_when_scan_cannot_run() {
    let outcome = run_with(["ffinder", "scan", "C:"], |_| {
        Err(CliError::scan_failed(
            "open volume handle failed: access denied; administrator/elevation may be required",
        ))
    });

    assert_eq!(outcome.exit_code, 1);
    assert!(outcome.stdout.is_empty());
    assert!(outcome.stderr.contains("status=error\n"));
    assert!(outcome.stderr.contains(
        "message=open volume handle failed: access denied; administrator/elevation may be required\n"
    ));
}
