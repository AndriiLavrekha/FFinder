//! Safe boundary and scaffolding for NTFS USN proof-of-concept work.
//!
//! Windows API calls and unsafe code stay inside this crate. Public APIs return
//! owned project values and must not expose raw handles, raw pointers, or
//! borrowed OS buffers above this boundary.

use std::collections::{HashMap, HashSet};

use ffinder_core_model::FileKey;

mod volume;

pub use volume::{
    DriveRoot, DriveRootError, DriveType, FilesystemMetadata, NtfsCandidate, UsnJournalMetadata,
    VolumeCandidateRejection, VolumeDiscoveryError, VolumeHandle, VolumeHandlePath, Win32Operation,
    classify_drive_root, discover_drive_roots, discover_ntfs_candidates, open_volume_handle,
    query_usn_journal, query_volume_filesystem,
};

const COMMON_HEADER_LEN: usize = 8;
const V2_HEADER_LEN: usize = 60;
const V3_HEADER_LEN: usize = 76;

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
    if bytes.len() % 2 != 0 {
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
