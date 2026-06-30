use ffinder_core_model::FileKey;
use ffinder_winfs_usn::{UsnParseError, UsnRecordVersion, parse_usn_record};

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

#[test]
fn parses_usn_record_v2_into_safe_project_owned_fields() {
    let record = parse_usn_record(&v2_record("report.txt")).unwrap();

    assert_eq!(record.version, UsnRecordVersion::V2);
    assert_eq!(record.file_key, FileKey::Ntfs64(0x0001_0000_0000_0042));
    assert_eq!(record.parent_key, FileKey::Ntfs64(0x0001_0000_0000_0005));
    assert_eq!(record.usn, 77);
    assert_eq!(record.reason, 0x0000_0100);
    assert_eq!(record.file_attributes, 0x20);
    assert_eq!(record.name, "report.txt");
}

#[test]
fn parses_usn_record_v3_into_safe_project_owned_fields() {
    let record = parse_usn_record(&v3_record("range.bin")).unwrap();

    assert_eq!(record.version, UsnRecordVersion::V3);
    assert_eq!(record.file_key, FileKey::FileId128([0x42; 16]));
    assert_eq!(record.parent_key, FileKey::FileId128([0x05; 16]));
    assert_eq!(record.usn, 88);
    assert_eq!(record.reason, 0x0000_0200);
    assert_eq!(record.file_attributes, 0x10);
    assert_eq!(record.name, "range.bin");
}

#[test]
fn parses_usn_record_v3_nonzero_minor_using_runtime_filename_offset() {
    let mut bytes = v3_record("minor.txt");
    bytes[6..8].copy_from_slice(&1_u16.to_le_bytes());

    let record = parse_usn_record(&bytes).unwrap();

    assert_eq!(record.version, UsnRecordVersion::V3);
    assert_eq!(record.name, "minor.txt");
}

#[test]
fn rejects_v3_file_name_bounds_outside_record() {
    let mut bytes = v3_record("a.txt");
    bytes[74..76].copy_from_slice(&100_u16.to_le_bytes());

    assert_eq!(
        parse_usn_record(&bytes).unwrap_err(),
        UsnParseError::InvalidFileNameBounds {
            offset: 100,
            length: 10,
            record_length: V3_HEADER_LEN + 10,
        }
    );
}

#[test]
fn rejects_v3_file_name_offset_inside_fixed_header() {
    let mut bytes = v3_record("a.txt");
    bytes[74..76].copy_from_slice(&74_u16.to_le_bytes());

    assert_eq!(
        parse_usn_record(&bytes).unwrap_err(),
        UsnParseError::InvalidFileNameBounds {
            offset: 74,
            length: 10,
            record_length: V3_HEADER_LEN + 10,
        }
    );
}

#[test]
fn rejects_v3_odd_file_name_length() {
    let mut bytes = v3_record("a.txt");
    bytes[72..74].copy_from_slice(&9_u16.to_le_bytes());

    assert_eq!(
        parse_usn_record(&bytes).unwrap_err(),
        UsnParseError::OddFileNameLength { length: 9 }
    );
}

#[test]
fn rejects_v3_invalid_utf16_name() {
    let mut bytes = v3_record("a.txt");
    let name_start = V3_HEADER_LEN;
    bytes[name_start..name_start + 2].copy_from_slice(&0xD800_u16.to_le_bytes());

    assert_eq!(
        parse_usn_record(&bytes).unwrap_err(),
        UsnParseError::InvalidUtf16Name
    );
}

#[test]
fn rejects_record_length_that_exceeds_buffer() {
    let mut bytes = v2_record("a.txt");
    bytes.truncate(bytes.len() - 2);

    assert_eq!(
        parse_usn_record(&bytes).unwrap_err(),
        UsnParseError::RecordLengthExceedsBuffer {
            record_length: V2_HEADER_LEN + 10,
            actual: V2_HEADER_LEN + 8,
        }
    );
}

#[test]
fn rejects_unknown_record_version() {
    let mut bytes = v2_record("a.txt");
    bytes[4..6].copy_from_slice(&9_u16.to_le_bytes());

    assert_eq!(
        parse_usn_record(&bytes).unwrap_err(),
        UsnParseError::UnsupportedVersion { major: 9, minor: 0 }
    );
}

#[test]
fn rejects_file_name_bounds_outside_record() {
    let mut bytes = v2_record("a.txt");
    bytes[58..60].copy_from_slice(&100_u16.to_le_bytes());

    assert_eq!(
        parse_usn_record(&bytes).unwrap_err(),
        UsnParseError::InvalidFileNameBounds {
            offset: 100,
            length: 10,
            record_length: V2_HEADER_LEN + 10,
        }
    );
}

#[test]
fn rejects_file_name_offset_inside_fixed_header() {
    let mut bytes = v2_record("a.txt");
    bytes[58..60].copy_from_slice(&58_u16.to_le_bytes());

    assert_eq!(
        parse_usn_record(&bytes).unwrap_err(),
        UsnParseError::InvalidFileNameBounds {
            offset: 58,
            length: 10,
            record_length: V2_HEADER_LEN + 10,
        }
    );
}
