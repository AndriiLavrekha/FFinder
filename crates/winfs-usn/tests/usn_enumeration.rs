use ffinder_core_model::FileKey;
use ffinder_winfs_usn::{
    UsnEnumerationBatch, UsnEnumerationError, UsnEnumerationLimits, UsnEnumerationOptions,
    UsnJournalMetadata, UsnParseError, UsnRecord, UsnRecordVersion, VolumeDiscoveryError,
    Win32Operation, collect_usn_enumeration_batches, parse_usn_enumeration_response,
};

#[cfg(windows)]
use ffinder_winfs_usn::{
    discover_ntfs_candidates, enumerate_usn_data_batch, open_volume_handle, query_usn_journal,
};

const V2_HEADER_LEN: usize = 60;
const V3_HEADER_LEN: usize = 76;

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

fn push_file_id128(bytes: &mut Vec<u8>, value: [u8; 16]) {
    bytes.extend_from_slice(&value);
}

fn v2_record(name: &str) -> Vec<u8> {
    let name_bytes: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let record_len = (V2_HEADER_LEN + name_bytes.len()) as u32;
    let mut bytes = Vec::with_capacity(record_len as usize);

    push_u32(&mut bytes, record_len);
    push_u16(&mut bytes, 2);
    push_u16(&mut bytes, 0);
    push_u64(&mut bytes, 0x0001_0000_0000_0042);
    push_u64(&mut bytes, 0x0001_0000_0000_0005);
    push_i64(&mut bytes, 77);
    push_i64(&mut bytes, 1_700_000_000);
    push_u32(&mut bytes, 0x0000_0100);
    push_u32(&mut bytes, 0);
    push_u32(&mut bytes, 11);
    push_u32(&mut bytes, 0x20);
    push_u16(&mut bytes, name_bytes.len() as u16);
    push_u16(&mut bytes, V2_HEADER_LEN as u16);
    bytes.extend_from_slice(&name_bytes);

    bytes
}

fn v3_record(name: &str) -> Vec<u8> {
    let name_bytes: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let record_len = (V3_HEADER_LEN + name_bytes.len()) as u32;
    let mut bytes = Vec::with_capacity(record_len as usize);

    push_u32(&mut bytes, record_len);
    push_u16(&mut bytes, 3);
    push_u16(&mut bytes, 0);
    push_file_id128(&mut bytes, [0x42; 16]);
    push_file_id128(&mut bytes, [0x05; 16]);
    push_i64(&mut bytes, 88);
    push_i64(&mut bytes, 1_800_000_000);
    push_u32(&mut bytes, 0x0000_0200);
    push_u32(&mut bytes, 0);
    push_u32(&mut bytes, 22);
    push_u32(&mut bytes, 0x10);
    push_u16(&mut bytes, name_bytes.len() as u16);
    push_u16(&mut bytes, V3_HEADER_LEN as u16);
    bytes.extend_from_slice(&name_bytes);

    bytes
}

fn enumeration_response(continuation: u64, records: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(&continuation.to_le_bytes());
    for record in records {
        bytes.extend_from_slice(record);
    }
    bytes
}

fn owned_record(key: u64, name: &str) -> UsnRecord {
    UsnRecord {
        version: UsnRecordVersion::V2,
        file_key: FileKey::Ntfs64(key),
        parent_key: FileKey::Ntfs64(5),
        usn: key as i64,
        reason: 0,
        file_attributes: 0,
        name: name.to_string(),
    }
}

#[test]
fn initial_enumeration_options_use_snapshot_high_usn() {
    let journal = UsnJournalMetadata::new(10, 20, 30, 40, 50, 60, 70);

    let options = UsnEnumerationOptions::initial(&journal);

    assert_eq!(options.start_file_reference_number, 0);
    assert_eq!(options.low_usn, 0);
    assert_eq!(options.high_usn, 30);
    assert!(options.output_buffer_size >= 8);
}

#[test]
fn rejects_enumeration_output_buffer_smaller_than_continuation_value() {
    let journal = UsnJournalMetadata::new(10, 20, 30, 40, 50, 60, 70);
    let options = UsnEnumerationOptions::initial(&journal).with_output_buffer_size(7);

    assert_eq!(
        options.validate().unwrap_err(),
        UsnEnumerationError::Boundary(VolumeDiscoveryError::BufferTooSmall {
            operation: Win32Operation::EnumUsnData,
            required: 8,
            actual: 7,
        })
    );
}

#[test]
fn maps_unexpected_enum_win32_code_without_exposing_raw_api_state() {
    assert_eq!(
        UsnEnumerationError::from_win32(9876),
        UsnEnumerationError::Boundary(VolumeDiscoveryError::UnexpectedWin32 {
            operation: Win32Operation::EnumUsnData,
            code: 9876,
        })
    );
}

#[test]
fn walks_enumeration_response_continuation_plus_v2_and_v3_records() {
    let response = enumeration_response(
        0x0001_0000_0000_1234,
        &[v2_record("a.txt"), v3_record("b.bin")],
    );

    let batch = parse_usn_enumeration_response(&response, false).unwrap();

    assert_eq!(
        batch.continuation_file_reference_number,
        0x0001_0000_0000_1234
    );
    assert!(!batch.has_more_data);
    assert_eq!(batch.records.len(), 2);
    assert_eq!(batch.records[0].version, UsnRecordVersion::V2);
    assert_eq!(
        batch.records[0].file_key,
        FileKey::Ntfs64(0x0001_0000_0000_0042)
    );
    assert_eq!(batch.records[0].name, "a.txt");
    assert_eq!(batch.records[1].version, UsnRecordVersion::V3);
    assert_eq!(batch.records[1].file_key, FileKey::FileId128([0x42; 16]));
    assert_eq!(batch.records[1].name, "b.bin");
}

#[test]
fn preserves_more_data_continuation_without_records() {
    let response = enumeration_response(0x55, &[]);

    let batch = parse_usn_enumeration_response(&response, true).unwrap();

    assert_eq!(batch.continuation_file_reference_number, 0x55);
    assert!(batch.has_more_data);
    assert!(batch.records.is_empty());
}

#[test]
fn rejects_response_shorter_than_continuation_value() {
    let err = parse_usn_enumeration_response(&[1, 2, 3, 4, 5, 6, 7], false).unwrap_err();

    assert_eq!(
        err,
        UsnEnumerationError::MalformedResponse {
            actual: 7,
            minimum: 8,
        }
    );
}

#[test]
fn reports_malformed_record_with_response_offset() {
    let mut truncated = v2_record("bad.txt");
    truncated.truncate(truncated.len() - 2);
    let response = enumeration_response(0x10, &[truncated]);

    let err = parse_usn_enumeration_response(&response, false).unwrap_err();

    assert_eq!(
        err,
        UsnEnumerationError::MalformedRecord {
            offset: 8,
            source: UsnParseError::RecordLengthExceedsBuffer {
                record_length: V2_HEADER_LEN + 14,
                actual: V2_HEADER_LEN + 12,
            },
        }
    );
}

#[test]
fn collects_batches_until_completion_and_advances_continuation() {
    let journal = UsnJournalMetadata::new(10, 20, 30, 40, 50, 60, 70);
    let initial = UsnEnumerationOptions::initial(&journal);
    let mut requested_starts = Vec::new();
    let mut batches = vec![
        UsnEnumerationBatch {
            continuation_file_reference_number: 100,
            records: vec![owned_record(10, "first.txt")],
            has_more_data: true,
        },
        UsnEnumerationBatch {
            continuation_file_reference_number: 200,
            records: vec![owned_record(11, "second.txt")],
            has_more_data: false,
        },
    ]
    .into_iter();

    let result =
        collect_usn_enumeration_batches(initial, UsnEnumerationLimits::new(4), |options| {
            requested_starts.push(options.start_file_reference_number);
            Ok(batches.next().unwrap())
        })
        .unwrap();

    assert_eq!(requested_starts, vec![0, 100]);
    assert_eq!(result.batches_processed, 2);
    assert_eq!(result.records.len(), 2);
    assert_eq!(result.continuation_file_reference_number, 200);
    assert!(!result.has_more_data);
    assert!(!result.limit_reached);
}

#[test]
fn stops_at_max_batches_preserving_more_data_continuation() {
    let journal = UsnJournalMetadata::new(10, 20, 30, 40, 50, 60, 70);
    let initial = UsnEnumerationOptions::initial(&journal);
    let mut calls = 0;

    let result =
        collect_usn_enumeration_batches(initial, UsnEnumerationLimits::new(1), |options| {
            calls += 1;
            assert_eq!(options.start_file_reference_number, 0);
            Ok(UsnEnumerationBatch {
                continuation_file_reference_number: 123,
                records: vec![owned_record(10, "first.txt")],
                has_more_data: true,
            })
        })
        .unwrap();

    assert_eq!(calls, 1);
    assert_eq!(result.batches_processed, 1);
    assert_eq!(result.records.len(), 1);
    assert_eq!(result.continuation_file_reference_number, 123);
    assert!(result.has_more_data);
    assert!(result.limit_reached);
}

#[test]
fn rejects_zero_max_batches_before_fetching_data() {
    let journal = UsnJournalMetadata::new(10, 20, 30, 40, 50, 60, 70);
    let initial = UsnEnumerationOptions::initial(&journal);

    let err = collect_usn_enumeration_batches(initial, UsnEnumerationLimits::new(0), |_| {
        panic!("collector must validate limits before fetching a batch")
    })
    .unwrap_err();

    assert_eq!(
        err,
        UsnEnumerationError::InvalidLimit {
            name: "max_batches",
            value: 0,
        }
    );
}

#[cfg(windows)]
#[test]
#[ignore = "manual/elevated Windows smoke test; requires an accessible NTFS candidate"]
fn smoke_enumerates_first_usn_batch_for_first_ntfs_candidate() {
    let Some(candidate) = discover_ntfs_candidates().unwrap().into_iter().next() else {
        return;
    };

    let handle = open_volume_handle(&candidate.root).unwrap();
    let metadata = query_usn_journal(&handle).unwrap();
    let batch =
        enumerate_usn_data_batch(&handle, &UsnEnumerationOptions::initial(&metadata)).unwrap();

    assert!(batch.continuation_file_reference_number > 0 || batch.records.is_empty());
}
