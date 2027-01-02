//! Safe boundary and scaffolding for NTFS USN proof-of-concept work.
//!
//! Windows API calls and unsafe code stay inside this crate. Public APIs return
//! owned project values and must not expose raw handles, raw pointers, or
//! borrowed OS buffers above this boundary.

use std::collections::{HashMap, HashSet};

use ffinder_core_model::FileKey;

mod changes;
mod volume;

pub use changes::{JournalChanges, JournalPosition, changes_since, journal_position};
pub use volume::{
    DriveRoot, DriveRootError, DriveType, FilesystemKind, FilesystemMetadata, NtfsCandidate,
    UsnFileIdentityKind, UsnJournalMetadata, UsnVolumeCandidate, VolumeCandidateRejection,
    VolumeDiscoveryError, VolumeHandle, VolumeHandlePath, Win32Operation, classify_drive_root,
    discover_drive_roots, discover_ntfs_candidates, enumerate_usn_data_batch, open_volume_handle,
    query_usn_journal, query_volume_filesystem, read_usn_journal_batch,
};

const COMMON_HEADER_LEN: usize = 8;
const ENUM_CONTINUATION_LEN: usize = 8;
const JOURNAL_READ_NEXT_USN_LEN: usize = 8;
const V2_HEADER_LEN: usize = 60;
const V3_HEADER_LEN: usize = 76;
const DEFAULT_ENUM_OUTPUT_BUFFER_SIZE: usize = 64 * 1024;
const DEFAULT_JOURNAL_READ_OUTPUT_BUFFER_SIZE: usize = 64 * 1024;
const DEFAULT_JOURNAL_READ_REASON_MASK: u32 = u32::MAX;
const USN_REASON_DATA_OVERWRITE: u32 = 0x0000_0001;
const USN_REASON_DATA_EXTEND: u32 = 0x0000_0002;
const USN_REASON_DATA_TRUNCATION: u32 = 0x0000_0004;
const USN_REASON_FILE_CREATE: u32 = 0x0000_0100;
const USN_REASON_FILE_DELETE: u32 = 0x0000_0200;
const USN_REASON_RENAME_OLD_NAME: u32 = 0x0000_1000;
const USN_REASON_RENAME_NEW_NAME: u32 = 0x0000_2000;
const USN_REASON_BASIC_INFO_CHANGE: u32 = 0x0000_8000;
const USN_METADATA_REASON_MASK: u32 = USN_REASON_DATA_OVERWRITE
    | USN_REASON_DATA_EXTEND
    | USN_REASON_DATA_TRUNCATION
    | USN_REASON_BASIC_INFO_CHANGE;
const USN_REASON_HARD_LINK_CHANGE: u32 = 0x0001_0000;
const USN_REASON_REPARSE_POINT_CHANGE: u32 = 0x0010_0000;
/// A folder with one of these may hold files that were not there before.
const USN_ARRIVAL_REASON_MASK: u32 =
    USN_REASON_FILE_CREATE | USN_REASON_RENAME_NEW_NAME | USN_REASON_REPARSE_POINT_CHANGE;
const USN_NAME_REASON_MASK: u32 = USN_ARRIVAL_REASON_MASK
    | USN_REASON_FILE_DELETE
    | USN_REASON_RENAME_OLD_NAME
    | USN_REASON_HARD_LINK_CHANGE;
const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;

/// USN record versions accepted by the current safe parser scaffold.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsnRecordVersion {
    V2,
    V3,
}

/// Project-owned representation of the USN fields needed by early indexing.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsnRecord {
    pub version: UsnRecordVersion,
    pub file_key: FileKey,
    pub parent_key: FileKey,
    pub usn: i64,
    pub reason: u32,
    pub file_attributes: u32,
    pub name: String,
}

/// Coarse replay-relevant interpretation of USN reason bits.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsnJournalChangeKind {
    Create,
    Delete,
    RenameOldName,
    RenameNewName,
    Metadata,
    Other,
}

#[must_use]
pub const fn classify_usn_journal_change(reason: u32) -> UsnJournalChangeKind {
    if reason & USN_REASON_RENAME_NEW_NAME != 0 {
        UsnJournalChangeKind::RenameNewName
    } else if reason & USN_REASON_RENAME_OLD_NAME != 0 {
        UsnJournalChangeKind::RenameOldName
    } else if reason & USN_REASON_FILE_DELETE != 0 {
        UsnJournalChangeKind::Delete
    } else if reason & USN_REASON_FILE_CREATE != 0 {
        UsnJournalChangeKind::Create
    } else if reason & USN_METADATA_REASON_MASK != 0 {
        UsnJournalChangeKind::Metadata
    } else {
        UsnJournalChangeKind::Other
    }
}

/// Validation failures produced while converting a raw USN record buffer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UsnParseError {
    BufferTooShort {
        actual: usize,
        minimum: usize,
    },
    RecordLengthTooSmall {
        record_length: usize,
        minimum: usize,
    },
    RecordLengthExceedsBuffer {
        record_length: usize,
        actual: usize,
    },
    UnsupportedVersion {
        major: u16,
        minor: u16,
    },
    InvalidFileNameBounds {
        offset: usize,
        length: usize,
        record_length: usize,
    },
    OddFileNameLength {
        length: usize,
    },
    InvalidUtf16Name,
}

/// Input options for one bounded `FSCTL_ENUM_USN_DATA` batch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsnEnumerationOptions {
    pub start_file_reference_number: u64,
    pub low_usn: i64,
    pub high_usn: i64,
    pub output_buffer_size: usize,
}

impl UsnEnumerationOptions {
    #[must_use]
    pub fn initial(journal: &UsnJournalMetadata) -> Self {
        Self {
            start_file_reference_number: 0,
            low_usn: 0,
            high_usn: journal.snapshot_high_usn(),
            output_buffer_size: DEFAULT_ENUM_OUTPUT_BUFFER_SIZE,
        }
    }

    #[must_use]
    pub fn continue_from(mut self, continuation_file_reference_number: u64) -> Self {
        self.start_file_reference_number = continuation_file_reference_number;
        self
    }

    #[must_use]
    pub fn with_output_buffer_size(mut self, output_buffer_size: usize) -> Self {
        self.output_buffer_size = output_buffer_size;
        self
    }

    pub fn validate(&self) -> Result<(), UsnEnumerationError> {
        if self.output_buffer_size < ENUM_CONTINUATION_LEN {
            return Err(VolumeDiscoveryError::BufferTooSmall {
                operation: Win32Operation::EnumUsnData,
                required: ENUM_CONTINUATION_LEN,
                actual: self.output_buffer_size,
            }
            .into());
        }

        Ok(())
    }
}

/// Owned output from one USN enumeration call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsnEnumerationBatch {
    pub continuation_file_reference_number: u64,
    pub records: Vec<UsnRecord>,
    pub has_more_data: bool,
}

/// Input options for one bounded `FSCTL_READ_USN_JOURNAL` batch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsnJournalReadOptions {
    pub start_usn: i64,
    pub reason_mask: u32,
    pub return_only_on_close: bool,
    pub timeout: u64,
    pub bytes_to_wait_for: u64,
    pub journal_id: u64,
    pub output_buffer_size: usize,
}

impl UsnJournalReadOptions {
    #[must_use]
    pub fn from_start_usn(journal: &UsnJournalMetadata, start_usn: i64) -> Self {
        Self {
            start_usn,
            reason_mask: DEFAULT_JOURNAL_READ_REASON_MASK,
            return_only_on_close: false,
            timeout: 0,
            bytes_to_wait_for: 0,
            journal_id: journal.journal_id,
            output_buffer_size: DEFAULT_JOURNAL_READ_OUTPUT_BUFFER_SIZE,
        }
    }

    #[must_use]
    pub fn continue_from(mut self, next_usn: i64) -> Self {
        self.start_usn = next_usn;
        self
    }

    #[must_use]
    pub fn with_output_buffer_size(mut self, output_buffer_size: usize) -> Self {
        self.output_buffer_size = output_buffer_size;
        self
    }

    pub fn validate(&self) -> Result<(), UsnJournalReadError> {
        if self.output_buffer_size < JOURNAL_READ_NEXT_USN_LEN {
            return Err(VolumeDiscoveryError::BufferTooSmall {
                operation: Win32Operation::ReadUsnJournal,
                required: JOURNAL_READ_NEXT_USN_LEN,
                actual: self.output_buffer_size,
            }
            .into());
        }

        Ok(())
    }
}

/// Owned output from one `FSCTL_READ_USN_JOURNAL` call.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsnJournalReadBatch {
    pub next_usn: i64,
    pub records: Vec<UsnRecord>,
}

/// Explicit stop limits for bounded repeated journal reads.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsnJournalReadLimits {
    pub max_batches: usize,
}

impl UsnJournalReadLimits {
    #[must_use]
    pub const fn new(max_batches: usize) -> Self {
        Self { max_batches }
    }

    fn validate(self) -> Result<(), UsnJournalReadError> {
        if self.max_batches == 0 {
            return Err(UsnJournalReadError::InvalidLimit {
                name: "max_batches",
                value: self.max_batches,
            });
        }

        Ok(())
    }
}

/// Owned output from a bounded repeated journal read.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundedUsnJournalRead {
    pub batches_processed: usize,
    pub records: Vec<UsnRecord>,
    pub next_usn: i64,
    pub limit_reached: bool,
}

/// Explicit stop limits for a bounded repeated USN enumeration pass.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct UsnEnumerationLimits {
    pub max_batches: usize,
}

impl UsnEnumerationLimits {
    #[must_use]
    pub const fn new(max_batches: usize) -> Self {
        Self { max_batches }
    }

    fn validate(self) -> Result<(), UsnEnumerationError> {
        if self.max_batches == 0 {
            return Err(UsnEnumerationError::InvalidLimit {
                name: "max_batches",
                value: self.max_batches,
            });
        }

        Ok(())
    }
}

/// Owned output from a bounded repeated USN enumeration pass.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct BoundedUsnEnumeration {
    pub batches_processed: usize,
    pub records: Vec<UsnRecord>,
    pub continuation_file_reference_number: u64,
    pub has_more_data: bool,
    pub limit_reached: bool,
}

/// Failures while issuing or parsing a USN enumeration batch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UsnEnumerationError {
    Boundary(VolumeDiscoveryError),
    MalformedResponse {
        actual: usize,
        minimum: usize,
    },
    MalformedRecord {
        offset: usize,
        source: UsnParseError,
    },
    InvalidLimit {
        name: &'static str,
        value: usize,
    },
}

/// Failures while issuing or parsing a USN journal read batch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum UsnJournalReadError {
    Boundary(VolumeDiscoveryError),
    MalformedResponse {
        actual: usize,
        minimum: usize,
    },
    MalformedRecord {
        offset: usize,
        source: UsnParseError,
    },
    InvalidLimit {
        name: &'static str,
        value: usize,
    },
}

impl From<VolumeDiscoveryError> for UsnEnumerationError {
    fn from(error: VolumeDiscoveryError) -> Self {
        Self::Boundary(error)
    }
}

impl From<VolumeDiscoveryError> for UsnJournalReadError {
    fn from(error: VolumeDiscoveryError) -> Self {
        Self::Boundary(error)
    }
}

impl UsnEnumerationError {
    #[must_use]
    pub const fn from_win32(code: u32) -> Self {
        Self::Boundary(VolumeDiscoveryError::from_win32(
            Win32Operation::EnumUsnData,
            code,
        ))
    }
}

impl UsnJournalReadError {
    #[must_use]
    pub const fn from_win32(code: u32) -> Self {
        Self::Boundary(VolumeDiscoveryError::from_win32(
            Win32Operation::ReadUsnJournal,
            code,
        ))
    }
}

/// Repeatedly fetch owned USN enumeration batches until completion or limits.
pub fn collect_usn_enumeration_batches<F>(
    initial_options: UsnEnumerationOptions,
    limits: UsnEnumerationLimits,
    mut fetch_batch: F,
) -> Result<BoundedUsnEnumeration, UsnEnumerationError>
where
    F: FnMut(&UsnEnumerationOptions) -> Result<UsnEnumerationBatch, UsnEnumerationError>,
{
    limits.validate()?;

    let mut options = initial_options;
    let mut records = Vec::new();
    let mut batches_processed = 0;
    let mut continuation_file_reference_number = options.start_file_reference_number;
    let mut has_more_data = false;

    while batches_processed < limits.max_batches {
        let batch = fetch_batch(&options)?;
        batches_processed += 1;
        continuation_file_reference_number = batch.continuation_file_reference_number;
        has_more_data = batch.has_more_data;
        records.extend(batch.records);

        if !has_more_data {
            break;
        }

        options = options.continue_from(continuation_file_reference_number);
    }

    Ok(BoundedUsnEnumeration {
        batches_processed,
        records,
        continuation_file_reference_number,
        has_more_data,
        limit_reached: has_more_data && batches_processed == limits.max_batches,
    })
}

/// Repeatedly fetch owned USN journal read batches until no progress or limits.
pub fn collect_usn_journal_read_batches<F>(
    initial_options: UsnJournalReadOptions,
    limits: UsnJournalReadLimits,
    mut fetch_batch: F,
) -> Result<BoundedUsnJournalRead, UsnJournalReadError>
where
    F: FnMut(&UsnJournalReadOptions) -> Result<UsnJournalReadBatch, UsnJournalReadError>,
{
    limits.validate()?;

    let mut options = initial_options;
    let mut records = Vec::new();
    let mut batches_processed = 0;
    let mut next_usn = options.start_usn;
    let mut limit_reached = false;

    while batches_processed < limits.max_batches {
        let batch = fetch_batch(&options)?;
        batches_processed += 1;
        let previous_start = options.start_usn;
        next_usn = batch.next_usn;
        let made_progress = next_usn > previous_start;
        records.extend(batch.records);

        if !made_progress {
            break;
        }

        if batches_processed == limits.max_batches {
            limit_reached = true;
            break;
        }

        options = options.continue_from(next_usn);
    }

    Ok(BoundedUsnJournalRead {
        batches_processed,
        records,
        next_usn,
        limit_reached,
    })
}

/// Walk an owned `FSCTL_ENUM_USN_DATA` response buffer into safe records.
pub fn parse_usn_enumeration_response(
    bytes: &[u8],
    has_more_data: bool,
) -> Result<UsnEnumerationBatch, UsnEnumerationError> {
    if bytes.len() < ENUM_CONTINUATION_LEN {
        return Err(UsnEnumerationError::MalformedResponse {
            actual: bytes.len(),
            minimum: ENUM_CONTINUATION_LEN,
        });
    }

    let continuation_file_reference_number = read_u64(bytes, 0);
    let mut offset = ENUM_CONTINUATION_LEN;
    let mut records = Vec::new();

    while offset < bytes.len() {
        let record = parse_usn_record(&bytes[offset..])
            .map_err(|source| UsnEnumerationError::MalformedRecord { offset, source })?;
        let record_len = read_u32(&bytes[offset..], 0) as usize;
        records.push(record);
        offset += record_len;
    }

    Ok(UsnEnumerationBatch {
        continuation_file_reference_number,
        records,
        has_more_data,
    })
}

/// Walk an owned `FSCTL_READ_USN_JOURNAL` response buffer into safe records.
pub fn parse_usn_journal_read_response(
    bytes: &[u8],
) -> Result<UsnJournalReadBatch, UsnJournalReadError> {
    if bytes.len() < JOURNAL_READ_NEXT_USN_LEN {
        return Err(UsnJournalReadError::MalformedResponse {
            actual: bytes.len(),
            minimum: JOURNAL_READ_NEXT_USN_LEN,
        });
    }

    let next_usn = read_i64(bytes, 0);
    let mut offset = JOURNAL_READ_NEXT_USN_LEN;
    let mut records = Vec::new();

    while offset < bytes.len() {
        let record = parse_usn_record(&bytes[offset..])
            .map_err(|source| UsnJournalReadError::MalformedRecord { offset, source })?;
        let record_len = read_u32(&bytes[offset..], 0) as usize;
        records.push(record);
        offset += record_len;
    }

    Ok(UsnJournalReadBatch { next_usn, records })
}

/// Parse one USN record byte slice into safe project-owned fields.
pub fn parse_usn_record(bytes: &[u8]) -> Result<UsnRecord, UsnParseError> {
    if bytes.len() < COMMON_HEADER_LEN {
        return Err(UsnParseError::BufferTooShort {
            actual: bytes.len(),
            minimum: COMMON_HEADER_LEN,
        });
    }

    let record_length = read_u32(bytes, 0) as usize;
    let major = read_u16(bytes, 4);
    let minor = read_u16(bytes, 6);

    if record_length > bytes.len() {
        return Err(UsnParseError::RecordLengthExceedsBuffer {
            record_length,
            actual: bytes.len(),
        });
    }

    match major {
        2 => parse_usn_record_v2(&bytes[..record_length], minor),
        3 => parse_usn_record_v3(&bytes[..record_length]),
        _ => Err(UsnParseError::UnsupportedVersion { major, minor }),
    }
}

fn parse_usn_record_v2(bytes: &[u8], minor: u16) -> Result<UsnRecord, UsnParseError> {
    let record_length = bytes.len();
    if record_length < V2_HEADER_LEN {
        return Err(UsnParseError::RecordLengthTooSmall {
            record_length,
            minimum: V2_HEADER_LEN,
        });
    }

    let name_length = read_u16(bytes, 56) as usize;
    let name_offset = read_u16(bytes, 58) as usize;
    let name_end = name_offset
        .checked_add(name_length)
        .filter(|end| name_offset >= V2_HEADER_LEN && *end <= record_length)
        .ok_or(UsnParseError::InvalidFileNameBounds {
            offset: name_offset,
            length: name_length,
            record_length,
        })?;

    let name = decode_utf16_name(&bytes[name_offset..name_end])?;

    Ok(UsnRecord {
        version: match minor {
            0 => UsnRecordVersion::V2,
            _ => return Err(UsnParseError::UnsupportedVersion { major: 2, minor }),
        },
        file_key: FileKey::Ntfs64(read_u64(bytes, 8)),
        parent_key: FileKey::Ntfs64(read_u64(bytes, 16)),
        usn: read_i64(bytes, 24),
        reason: read_u32(bytes, 40),
        file_attributes: read_u32(bytes, 52),
        name,
    })
}

fn parse_usn_record_v3(bytes: &[u8]) -> Result<UsnRecord, UsnParseError> {
    let record_length = bytes.len();
    if record_length < V3_HEADER_LEN {
        return Err(UsnParseError::RecordLengthTooSmall {
            record_length,
            minimum: V3_HEADER_LEN,
        });
    }

    let name_length = read_u16(bytes, 72) as usize;
    let name_offset = read_u16(bytes, 74) as usize;
    let name_end = name_offset
        .checked_add(name_length)
        .filter(|end| name_offset >= V3_HEADER_LEN && *end <= record_length)
        .ok_or(UsnParseError::InvalidFileNameBounds {
            offset: name_offset,
            length: name_length,
            record_length,
        })?;

    let name = decode_utf16_name(&bytes[name_offset..name_end])?;

    Ok(UsnRecord {
        version: UsnRecordVersion::V3,
        file_key: FileKey::FileId128(read_file_id128(bytes, 8)),
        parent_key: FileKey::FileId128(read_file_id128(bytes, 24)),
        usn: read_i64(bytes, 40),
        reason: read_u32(bytes, 56),
        file_attributes: read_u32(bytes, 68),
        name,
    })
}

fn decode_utf16_name(bytes: &[u8]) -> Result<String, UsnParseError> {
    if !bytes.len().is_multiple_of(2) {
        return Err(UsnParseError::OddFileNameLength {
            length: bytes.len(),
        });
    }

    let code_units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|chunk| u16::from_le_bytes([chunk[0], chunk[1]]))
        .collect();

    String::from_utf16(&code_units).map_err(|_| UsnParseError::InvalidUtf16Name)
}

fn read_u16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn read_u32(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
    ])
}

fn read_u64(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

fn read_file_id128(bytes: &[u8], offset: usize) -> [u8; 16] {
    let mut value = [0; 16];
    value.copy_from_slice(&bytes[offset..offset + 16]);
    value
}

fn read_i64(bytes: &[u8], offset: usize) -> i64 {
    i64::from_le_bytes([
        bytes[offset],
        bytes[offset + 1],
        bytes[offset + 2],
        bytes[offset + 3],
        bytes[offset + 4],
        bytes[offset + 5],
        bytes[offset + 6],
        bytes[offset + 7],
    ])
}

/// One parent/name edge extracted from a parsed filesystem record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PathEntry {
    pub key: FileKey,
    pub parent: FileKey,
    pub name: String,
}

impl PathEntry {
    #[must_use]
    pub fn new(key: FileKey, parent: FileKey, name: impl Into<String>) -> Self {
        Self {
            key,
            parent,
            name: name.into(),
        }
    }
}

/// In-memory parent/name table for proof-of-concept path reconstruction.
#[derive(Clone, Debug)]
pub struct PathTable {
    root: FileKey,
    entries: HashMap<FileKey, PathEntry>,
}

impl PathTable {
    #[must_use]
    pub fn new(root: FileKey) -> Self {
        Self {
            root,
            entries: HashMap::new(),
        }
    }

    pub fn insert(&mut self, entry: PathEntry) {
        self.entries.insert(entry.key, entry);
    }

    pub fn reconstruct_absolute_path(
        &self,
        volume_prefix: &str,
        key: FileKey,
    ) -> Result<String, PathReconstructionError> {
        let mut current = key;
        let mut visited = HashSet::new();
        let mut components = Vec::new();

        loop {
            if current == self.root {
                break;
            }

            if !visited.insert(current) {
                return Err(PathReconstructionError::Cycle(current));
            }

            let entry = self
                .entries
                .get(&current)
                .ok_or(PathReconstructionError::MissingEntry(current))?;
            components.push(entry.name.as_str());
            current = entry.parent;
        }

        components.reverse();
        let mut path = format!("{volume_prefix}\\");
        path.push_str(&components.join("\\"));
        Ok(path)
    }
}

/// Path reconstruction failures from an incomplete or malformed parent table.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum PathReconstructionError {
    MissingEntry(FileKey),
    Cycle(FileKey),
}
