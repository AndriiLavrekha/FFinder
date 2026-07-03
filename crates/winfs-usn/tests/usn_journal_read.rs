use ffinder_core_model::FileKey;
use ffinder_winfs_usn::{
    UsnJournalChangeKind, UsnJournalMetadata, UsnJournalReadBatch, UsnJournalReadError,
    UsnJournalReadLimits, UsnJournalReadOptions, UsnParseError, UsnRecordVersion,
    VolumeDiscoveryError, Win32Operation, classify_usn_journal_change,
    collect_usn_journal_read_batches, parse_usn_journal_read_response,
};

#[cfg(windows)]
use ffinder_winfs_usn::{
    discover_ntfs_candidates, open_volume_handle, query_usn_journal, read_usn_journal_batch,
};

const V2_HEADER_LEN: usize = 60;

fn push_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push_u64(bytes: &mut Vec<u8>, value: u64) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push_i64(bytes: &mut Vec<u8>, value: i64) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn v2_record(usn: i64, reason: u32, name: &str) -> Vec<u8> {
    let name_bytes: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let record_len = (V2_HEADER_LEN + name_bytes.len()) as u32;
    let mut bytes = Vec::with_capacity(record_len as usize);

    push_u32(&mut bytes, record_len);
    push_u16(&mut bytes, 2);
    push_u16(&mut bytes, 0);
    push_u64(&mut bytes, 0x0001_0000_0000_0042);
    push_u64(&mut bytes, 0x0001_0000_0000_0005);
    push_i64(&mut bytes, usn);
    push_i64(&mut bytes, 1_700_000_000);
    push_u32(&mut bytes, reason);
    push_u32(&mut bytes, 0);
    push_u32(&mut bytes, 11);
    push_u32(&mut bytes, 0x20);
    push_u16(&mut bytes, name_bytes.len() as u16);
    push_u16(&mut bytes, V2_HEADER_LEN as u16);
    bytes.extend_from_slice(&name_bytes);

    bytes
}

fn journal_read_response(next_usn: i64, records: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&next_usn.to_le_bytes());
    for record in records {
        bytes.extend_from_slice(record);
    }
    bytes
}

fn owned_batch(next_usn: i64, usn: i64, name: &str) -> UsnJournalReadBatch {
    UsnJournalReadBatch {
        next_usn,
        records: vec![ffinder_winfs_usn::UsnRecord {
            version: UsnRecordVersion::V2,
            file_key: FileKey::Ntfs64(usn as u64),
            parent_key: FileKey::Ntfs64(5),
            usn,
            reason: 0,
            file_attributes: 0,
            name: name.to_owned(),
        }],
    }
}

#[test]
fn journal_read_options_start_at_checkpoint_and_validate_output_buffer() {
    let journal = UsnJournalMetadata::new(77, 100, 900, 100, 10_000, 0, 0);

    let options = UsnJournalReadOptions::from_start_usn(&journal, 500);

    assert_eq!(options.start_usn, 500);
    assert_eq!(options.journal_id, 77);
    assert_ne!(options.reason_mask, 0);
    assert!(!options.return_only_on_close);
    assert!(options.output_buffer_size >= 8);

    let too_small = options.with_output_buffer_size(7);
    assert_eq!(
        too_small.validate().unwrap_err(),
        UsnJournalReadError::Boundary(VolumeDiscoveryError::BufferTooSmall {
            operation: Win32Operation::ReadUsnJournal,
            required: 8,
            actual: 7,
        })
    );
}

#[test]
fn walks_journal_read_response_next_usn_plus_records() {
    let response = journal_read_response(150, &[v2_record(120, 0x0000_0100, "changed.txt")]);

    let batch = parse_usn_journal_read_response(&response).expect("response parses");

    assert_eq!(batch.next_usn, 150);
    assert_eq!(batch.records.len(), 1);
    assert_eq!(batch.records[0].version, UsnRecordVersion::V2);
    assert_eq!(
        batch.records[0].file_key,
        FileKey::Ntfs64(0x0001_0000_0000_0042)
    );
    assert_eq!(batch.records[0].reason, 0x0000_0100);
    assert_eq!(batch.records[0].name, "changed.txt");
}

#[test]
fn rejects_short_or_malformed_journal_read_response() {
    assert_eq!(
        parse_usn_journal_read_response(&[1, 2, 3, 4, 5, 6, 7]).unwrap_err(),
        UsnJournalReadError::MalformedResponse {
            actual: 7,
            minimum: 8,
        }
    );

    let mut truncated = v2_record(120, 0x100, "bad.txt");
    truncated.truncate(truncated.len() - 2);
    let response = journal_read_response(130, &[truncated]);

    assert_eq!(
        parse_usn_journal_read_response(&response).unwrap_err(),
        UsnJournalReadError::MalformedRecord {
            offset: 8,
            source: UsnParseError::RecordLengthExceedsBuffer {
                record_length: V2_HEADER_LEN + 14,
                actual: V2_HEADER_LEN + 12,
            },
        }
    );
}

#[test]
fn collects_journal_read_batches_until_no_progress_or_limit() {
    let journal = UsnJournalMetadata::new(77, 100, 900, 100, 10_000, 0, 0);
    let initial = UsnJournalReadOptions::from_start_usn(&journal, 500);
    let mut requested_starts = Vec::new();
    let mut batches = vec![
        owned_batch(600, 500, "first.txt"),
        owned_batch(600, 600, "second.txt"),
    ]
    .into_iter();

    let collected =
        collect_usn_journal_read_batches(initial, UsnJournalReadLimits::new(4), |options| {
            requested_starts.push(options.start_usn);
            Ok(batches.next().unwrap())
        })
        .expect("journal batches collect");

    assert_eq!(requested_starts, vec![500, 600]);
    assert_eq!(collected.batches_processed, 2);
    assert_eq!(collected.next_usn, 600);
    assert_eq!(collected.records.len(), 2);
    assert!(!collected.limit_reached);
}

#[test]
fn journal_read_collection_reports_limit_reached() {
    let journal = UsnJournalMetadata::new(77, 100, 900, 100, 10_000, 0, 0);
    let initial = UsnJournalReadOptions::from_start_usn(&journal, 500);

    let collected = collect_usn_journal_read_batches(initial, UsnJournalReadLimits::new(1), |_| {
        Ok(owned_batch(600, 500, "first.txt"))
    })
    .expect("journal batches collect");

    assert_eq!(collected.batches_processed, 1);
    assert_eq!(collected.next_usn, 600);
    assert_eq!(collected.records.len(), 1);
    assert!(collected.limit_reached);
}

#[test]
fn classifies_usn_reasons_into_replay_relevant_change_kinds() {
    assert_eq!(
        classify_usn_journal_change(0x0000_0100),
        UsnJournalChangeKind::Create
    );
    assert_eq!(
        classify_usn_journal_change(0x0000_0200),
        UsnJournalChangeKind::Delete
    );
    assert_eq!(
        classify_usn_journal_change(0x0000_1000),
        UsnJournalChangeKind::RenameOldName
    );
    assert_eq!(
        classify_usn_journal_change(0x0000_2000),
        UsnJournalChangeKind::RenameNewName
    );
    assert_eq!(
        classify_usn_journal_change(0x0000_0001 | 0x0000_8000),
        UsnJournalChangeKind::Metadata
    );
    assert_eq!(classify_usn_journal_change(0), UsnJournalChangeKind::Other);
}

#[cfg(windows)]
#[test]
#[ignore = "manual/elevated Windows smoke test; requires an accessible NTFS candidate"]
fn smoke_reads_usn_journal_batch_for_first_ntfs_candidate() {
    let Some(candidate) = discover_ntfs_candidates().unwrap().into_iter().next() else {
        return;
    };

    let handle = open_volume_handle(&candidate.root).unwrap();
    let metadata = query_usn_journal(&handle).unwrap();
    let options = UsnJournalReadOptions::from_start_usn(&metadata, metadata.first_usn);
    let batch = read_usn_journal_batch(&handle, &options).unwrap();

    assert!(batch.next_usn >= metadata.first_usn);
}
