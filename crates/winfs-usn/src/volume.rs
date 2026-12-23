#[cfg(windows)]
use std::ffi::OsString;
#[cfg(windows)]
use std::os::windows::ffi::{OsStrExt, OsStringExt};
#[cfg(windows)]
use std::path::{Component, Prefix};
use std::path::{Path, PathBuf};

use ffinder_core_model::FileKey;

use crate::{
    UsnEnumerationBatch, UsnEnumerationError, UsnEnumerationOptions, UsnJournalReadBatch,
    UsnJournalReadError, UsnJournalReadOptions, parse_usn_enumeration_response,
    parse_usn_journal_read_response,
};

const FILE_SUPPORTS_USN_JOURNAL_FLAG: u32 = 0x0200_0000;
const ENUM_CONTINUATION_LEN: usize = 8;

/// Normalized drive-letter root path, for example `C:\`.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct DriveRoot {
    value: String,
    drive_letter: char,
}

impl DriveRoot {
    pub fn new(value: &str) -> Result<Self, DriveRootError> {
        let chars: Vec<char> = value.chars().collect();
        let valid_len =
            chars.len() == 2 || (chars.len() == 3 && (chars[2] == '\\' || chars[2] == '/'));

        if !valid_len || !chars[0].is_ascii_alphabetic() || chars[1] != ':' {
            return Err(DriveRootError);
        }

        let drive_letter = chars[0].to_ascii_uppercase();
        Ok(Self {
            value: format!("{drive_letter}:\\"),
            drive_letter,
        })
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }

    #[must_use]
    pub fn drive_letter(&self) -> char {
        self.drive_letter
    }

    #[must_use]
    pub fn volume_handle_path(&self) -> VolumeHandlePath {
        VolumeHandlePath {
            value: format!(r"\\.\{}:", self.drive_letter),
        }
    }

    fn to_wide_null(&self) -> Vec<u16> {
        self.value
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    }
}

/// Owned path form used to open a volume handle, for example `\\.\C:`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct VolumeHandlePath {
    value: String,
}

impl VolumeHandlePath {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }

    #[cfg(windows)]
    fn to_wide_null(&self) -> Vec<u16> {
        self.value
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect()
    }
}

/// Invalid drive-letter root syntax.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DriveRootError;

/// Project-owned equivalent of the `GetDriveTypeW` result categories.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DriveType {
    Unknown,
    NoRootDir,
    Removable,
    Fixed,
    Remote,
    Cdrom,
    Ramdisk,
}

impl DriveType {
    #[must_use]
    pub const fn from_win32_code(code: u32) -> Self {
        match code {
            1 => Self::NoRootDir,
            2 => Self::Removable,
            3 => Self::Fixed,
            4 => Self::Remote,
            5 => Self::Cdrom,
            6 => Self::Ramdisk,
            _ => Self::Unknown,
        }
    }

    #[must_use]
    pub const fn is_phase01_default_candidate(self) -> bool {
        matches!(self, Self::Fixed)
    }
}

/// Owned filesystem metadata returned by `GetVolumeInformationW`.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FilesystemMetadata {
    pub volume_serial_number: u32,
    pub maximum_component_length: u32,
    pub filesystem_flags: u32,
    name: String,
}

impl FilesystemMetadata {
    #[must_use]
    pub fn new(
        volume_serial_number: u32,
        maximum_component_length: u32,
        filesystem_flags: u32,
        name: &str,
    ) -> Self {
        Self {
            volume_serial_number,
            maximum_component_length,
            filesystem_flags,
            name: name.to_ascii_uppercase(),
        }
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn is_ntfs(&self) -> bool {
        self.name == "NTFS"
    }

    #[must_use]
    pub fn kind(&self) -> FilesystemKind {
        match self.name.as_str() {
            "NTFS" => FilesystemKind::Ntfs,
            "REFS" => FilesystemKind::Refs,
            value => FilesystemKind::Other(value.to_owned()),
        }
    }

    #[must_use]
    pub const fn supports_usn_journal(&self) -> bool {
        self.filesystem_flags & FILE_SUPPORTS_USN_JOURNAL_FLAG != 0
    }

    #[must_use]
    pub fn usn_file_identity_kind(&self) -> Option<UsnFileIdentityKind> {
        if !self.supports_usn_journal() {
            return None;
        }

        match self.kind() {
            FilesystemKind::Ntfs => Some(UsnFileIdentityKind::Ntfs64),
            FilesystemKind::Refs => Some(UsnFileIdentityKind::Refs128),
            FilesystemKind::Other(_) => None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FilesystemKind {
    Ntfs,
    Refs,
    Other(String),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UsnFileIdentityKind {
    Ntfs64,
    Refs128,
}

/// Safe candidate for the later Phase 01 volume-handle/USN slice.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NtfsCandidate {
    pub root: DriveRoot,
    pub drive_type: DriveType,
    pub filesystem: FilesystemMetadata,
}

impl NtfsCandidate {
    pub fn from_parts(
        root: DriveRoot,
        drive_type: DriveType,
        filesystem: FilesystemMetadata,
    ) -> Result<Self, VolumeCandidateRejection> {
        if !drive_type.is_phase01_default_candidate() {
            return Err(VolumeCandidateRejection::SkippedDriveType(drive_type));
        }

        if !filesystem.is_ntfs() {
            return Err(VolumeCandidateRejection::UnsupportedFilesystem(
                filesystem.name().to_string(),
            ));
        }

        Ok(Self {
            root,
            drive_type,
            filesystem,
        })
    }
}

/// Safe candidate for USN-backed indexing on documented filesystem shapes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsnVolumeCandidate {
    pub root: DriveRoot,
    pub drive_type: DriveType,
    pub filesystem: FilesystemMetadata,
    pub file_identity_kind: UsnFileIdentityKind,
}

impl UsnVolumeCandidate {
    pub fn from_parts(
        root: DriveRoot,
        drive_type: DriveType,
        filesystem: FilesystemMetadata,
    ) -> Result<Self, VolumeCandidateRejection> {
        if !drive_type.is_phase01_default_candidate() {
            return Err(VolumeCandidateRejection::SkippedDriveType(drive_type));
        }

        let filesystem_name = filesystem.name().to_string();
        let file_identity_kind =
            filesystem
                .usn_file_identity_kind()
                .ok_or_else(|| match filesystem.kind() {
                    FilesystemKind::Ntfs | FilesystemKind::Refs => {
                        VolumeCandidateRejection::MissingUsnJournalSupport(filesystem_name)
                    }
                    FilesystemKind::Other(name) => {
                        VolumeCandidateRejection::UnsupportedFilesystem(name)
                    }
                })?;

        Ok(Self {
            root,
            drive_type,
            filesystem,
            file_identity_kind,
        })
    }
}

/// Reason a discovered root is not a Phase 01 NTFS candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VolumeCandidateRejection {
    SkippedDriveType(DriveType),
    UnsupportedFilesystem(String),
    MissingUsnJournalSupport(String),
}

/// Windows API operation used for stable error diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Win32Operation {
    GetLogicalDriveStrings,
    GetVolumeInformation,
    OpenVolumeHandle,
    QueryUsnJournal,
    EnumUsnData,
    ReadUsnJournal,
}

/// Stable error categories for the Windows filesystem boundary.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VolumeDiscoveryError {
    UnsupportedPlatform,
    InvalidDriveRoot(DriveRootError),
    BufferTooSmall {
        operation: Win32Operation,
        required: usize,
        actual: usize,
    },
    InvalidUtf16 {
        operation: Win32Operation,
    },
    AccessDenied {
        operation: Win32Operation,
        code: u32,
    },
    SharingViolation {
        operation: Win32Operation,
        code: u32,
    },
    OfflineOrNotReady {
        operation: Win32Operation,
        code: u32,
    },
    InvalidHandle {
        operation: Win32Operation,
        code: u32,
    },
    JournalUnavailable {
        operation: Win32Operation,
        code: u32,
    },
    UnexpectedWin32 {
        operation: Win32Operation,
        code: u32,
    },
}

impl VolumeDiscoveryError {
    #[must_use]
    pub const fn from_win32(operation: Win32Operation, code: u32) -> Self {
        match code {
            5 | 1314 => Self::AccessDenied { operation, code },
            32 => Self::SharingViolation { operation, code },
            6 => Self::InvalidHandle { operation, code },
            3 | 21 => Self::OfflineOrNotReady { operation, code },
            1178 | 1179 => Self::JournalUnavailable { operation, code },
            _ => Self::UnexpectedWin32 { operation, code },
        }
    }
}

/// Owned subset of `USN_JOURNAL_DATA_V0` used by Phase 01.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct UsnJournalMetadata {
    pub journal_id: u64,
    pub first_usn: i64,
    pub next_usn: i64,
    pub lowest_valid_usn: i64,
    pub max_usn: i64,
    pub maximum_size: u64,
    pub allocation_delta: u64,
}

impl UsnJournalMetadata {
    #[must_use]
    pub const fn new(
        journal_id: u64,
        first_usn: i64,
        next_usn: i64,
        lowest_valid_usn: i64,
        max_usn: i64,
        maximum_size: u64,
        allocation_delta: u64,
    ) -> Self {
        Self {
            journal_id,
            first_usn,
            next_usn,
            lowest_valid_usn,
            max_usn,
            maximum_size,
            allocation_delta,
        }
    }

    #[must_use]
    pub const fn snapshot_high_usn(&self) -> i64 {
        self.next_usn
    }
}

/// RAII owner for a Windows volume handle. The raw handle never crosses this boundary.
pub struct VolumeHandle {
    #[cfg(windows)]
    raw: sys::Handle,
}

#[cfg(windows)]
impl Drop for VolumeHandle {
    fn drop(&mut self) {
        if !sys::is_invalid_handle(self.raw) {
            // SAFETY: self.raw is owned by this VolumeHandle and is not exposed
            // outside this module. Drop runs at most once for this owner.
            unsafe {
                let _ = sys::CloseHandle(self.raw);
            }
        }
    }
}

impl From<DriveRootError> for VolumeDiscoveryError {
    fn from(error: DriveRootError) -> Self {
        Self::InvalidDriveRoot(error)
    }
}

#[cfg(windows)]
pub fn discover_drive_roots() -> Result<Vec<DriveRoot>, VolumeDiscoveryError> {
    let required = {
        // SAFETY: Passing a zero length and null output buffer is the documented
        // sizing call pattern for GetLogicalDriveStringsW; no Rust reference is
        // created from the null pointer.
        unsafe { sys::GetLogicalDriveStringsW(0, std::ptr::null_mut()) }
    };

    if required == 0 {
        return Err(last_win32_error(Win32Operation::GetLogicalDriveStrings));
    }

    let mut buffer = vec![0_u16; required as usize];
    let written = {
        // SAFETY: buffer is an owned, writable UTF-16 buffer with length passed
        // in WCHAR units as required by GetLogicalDriveStringsW. The pointer is
        // valid for the duration of the call and the API writes at most the
        // supplied length.
        unsafe { sys::GetLogicalDriveStringsW(buffer.len() as u32, buffer.as_mut_ptr()) }
    };

    if written == 0 {
        return Err(last_win32_error(Win32Operation::GetLogicalDriveStrings));
    }

    if written as usize >= buffer.len() {
        return Err(VolumeDiscoveryError::BufferTooSmall {
            operation: Win32Operation::GetLogicalDriveStrings,
            required: written as usize,
            actual: buffer.len(),
        });
    }

    parse_logical_drive_strings(&buffer[..written as usize])
}

#[cfg(not(windows))]
pub fn discover_drive_roots() -> Result<Vec<DriveRoot>, VolumeDiscoveryError> {
    Err(VolumeDiscoveryError::UnsupportedPlatform)
}

#[cfg(windows)]
pub fn classify_drive_root(root: &DriveRoot) -> Result<DriveType, VolumeDiscoveryError> {
    let root_wide = root.to_wide_null();
    let drive_type = {
        // SAFETY: root_wide is an owned, NUL-terminated UTF-16 string derived
        // from a validated drive-letter root. The pointer remains valid for the
        // duration of the GetDriveTypeW call.
        unsafe { sys::GetDriveTypeW(root_wide.as_ptr()) }
    };

    Ok(DriveType::from_win32_code(drive_type))
}

#[cfg(not(windows))]
pub fn classify_drive_root(_root: &DriveRoot) -> Result<DriveType, VolumeDiscoveryError> {
    Err(VolumeDiscoveryError::UnsupportedPlatform)
}

#[cfg(windows)]
pub fn query_volume_filesystem(
    root: &DriveRoot,
) -> Result<FilesystemMetadata, VolumeDiscoveryError> {
    const FILESYSTEM_NAME_CAPACITY: usize = 260;

    let root_wide = root.to_wide_null();
    let mut volume_serial_number = 0_u32;
    let mut maximum_component_length = 0_u32;
    let mut filesystem_flags = 0_u32;
    let mut filesystem_name = vec![0_u16; FILESYSTEM_NAME_CAPACITY];

    let ok = {
        // SAFETY: root_wide is a validated, NUL-terminated UTF-16 root path.
        // Optional output buffers for the volume label are null because this
        // boundary does not request them. The numeric outputs and filesystem
        // name buffer are owned, writable storage with sizes passed in WCHAR
        // units, and all pointers remain valid for the duration of the call.
        unsafe {
            sys::GetVolumeInformationW(
                root_wide.as_ptr(),
                std::ptr::null_mut(),
                0,
                &mut volume_serial_number,
                &mut maximum_component_length,
                &mut filesystem_flags,
                filesystem_name.as_mut_ptr(),
                filesystem_name.len() as u32,
            )
        }
    };

    if ok == 0 {
        return Err(last_win32_error(Win32Operation::GetVolumeInformation));
    }

    let name_len = filesystem_name
        .iter()
        .position(|code_unit| *code_unit == 0)
        .unwrap_or(filesystem_name.len());
    let name = String::from_utf16(&filesystem_name[..name_len]).map_err(|_| {
        VolumeDiscoveryError::InvalidUtf16 {
            operation: Win32Operation::GetVolumeInformation,
        }
    })?;

    Ok(FilesystemMetadata::new(
        volume_serial_number,
        maximum_component_length,
        filesystem_flags,
        &name,
    ))
}

#[cfg(not(windows))]
pub fn query_volume_filesystem(
    _root: &DriveRoot,
) -> Result<FilesystemMetadata, VolumeDiscoveryError> {
    Err(VolumeDiscoveryError::UnsupportedPlatform)
}

pub fn discover_ntfs_candidates() -> Result<Vec<NtfsCandidate>, VolumeDiscoveryError> {
    let mut candidates = Vec::new();

    for root in discover_drive_roots()? {
        let drive_type = classify_drive_root(&root)?;
        if !drive_type.is_phase01_default_candidate() {
            continue;
        }

        let filesystem = query_volume_filesystem(&root)?;
        if let Ok(candidate) = NtfsCandidate::from_parts(root, drive_type, filesystem) {
            candidates.push(candidate);
        }
    }

    Ok(candidates)
}

#[cfg(windows)]
pub fn open_volume_handle(root: &DriveRoot) -> Result<VolumeHandle, VolumeDiscoveryError> {
    let handle_path = root.volume_handle_path();
    let handle_path_wide = handle_path.to_wide_null();
    let handle = {
        // SAFETY: handle_path_wide is an owned, NUL-terminated UTF-16 string in
        // documented volume-handle form (`\\.\X:`). Null security attributes
        // and template handle are accepted by CreateFileW. The requested access
        // is read-only, sharing is read/write, and OPEN_EXISTING avoids create
        // or modify behavior.
        unsafe {
            sys::CreateFileW(
                handle_path_wide.as_ptr(),
                sys::GENERIC_READ,
                sys::FILE_SHARE_READ | sys::FILE_SHARE_WRITE,
                std::ptr::null_mut(),
                sys::OPEN_EXISTING,
                sys::FILE_ATTRIBUTE_NORMAL,
                std::ptr::null_mut(),
            )
        }
    };

    if sys::is_invalid_handle(handle) {
        return Err(last_win32_error(Win32Operation::OpenVolumeHandle));
    }

    Ok(VolumeHandle { raw: handle })
}

#[cfg(not(windows))]
pub fn open_volume_handle(_root: &DriveRoot) -> Result<VolumeHandle, VolumeDiscoveryError> {
    Err(VolumeDiscoveryError::UnsupportedPlatform)
}

/// Opens the root folder of the drive that holds `path`. Unlike the volume
/// itself, this needs no administrator rights.
#[cfg(windows)]
pub(crate) fn open_volume_root(path: &Path) -> Option<VolumeHandle> {
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return None;
    };
    let (Prefix::Disk(letter) | Prefix::VerbatimDisk(letter)) = prefix.kind() else {
        return None;
    };
    open_folder(Path::new(&format!("{}:\\", char::from(letter))))
}

#[cfg(windows)]
fn open_folder(path: &Path) -> Option<VolumeHandle> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let raw = {
        // SAFETY: wide is an owned, NUL-terminated UTF-16 string. Null security
        // attributes and template handle are accepted. The access only covers
        // attributes, and OPEN_EXISTING never creates anything.
        unsafe {
            sys::CreateFileW(
                wide.as_ptr(),
                sys::FILE_READ_ATTRIBUTES,
                sys::FILE_SHARE_ALL,
                std::ptr::null_mut(),
                sys::OPEN_EXISTING,
                sys::FILE_FLAG_BACKUP_SEMANTICS,
                std::ptr::null_mut(),
            )
        }
    };
    (!sys::is_invalid_handle(raw)).then_some(VolumeHandle { raw })
}

/// The real path of a folder, with links and letter case resolved.
#[cfg(windows)]
pub(crate) fn final_path(path: &Path) -> Option<PathBuf> {
    handle_path(&open_folder(path)?)
}

/// The current path of a folder on this volume. `None` if it is gone or
/// denies access.
#[cfg(windows)]
pub(crate) fn path_by_id(volume: &VolumeHandle, key: FileKey) -> Option<PathBuf> {
    let FileKey::Ntfs64(id) = key else {
        return None;
    };
    let descriptor = sys::FileIdDescriptor {
        size: std::mem::size_of::<sys::FileIdDescriptor>() as u32,
        kind: sys::FILE_ID_TYPE,
        id,
        unused: 0,
    };
    let raw = {
        // SAFETY: volume.raw is a valid handle on the wanted volume.
        // descriptor is an owned FILE_ID_DESCRIPTOR with its documented size
        // and the plain file ID type. Null security attributes are accepted.
        unsafe {
            sys::OpenFileById(
                volume.raw,
                &descriptor,
                sys::FILE_READ_ATTRIBUTES,
                sys::FILE_SHARE_ALL,
                std::ptr::null_mut(),
                sys::FILE_FLAG_BACKUP_SEMANTICS,
            )
        }
    };
    if sys::is_invalid_handle(raw) {
        return None;
    }
    handle_path(&VolumeHandle { raw })
}

#[cfg(windows)]
fn handle_path(handle: &VolumeHandle) -> Option<PathBuf> {
    // The longest path that Windows supports, with its end marker.
    let mut buffer = vec![0_u16; 32 * 1024];
    let length = {
        // SAFETY: handle.raw is a valid handle owned by VolumeHandle. buffer is
        // owned writable storage and its length is passed in characters.
        unsafe {
            sys::GetFinalPathNameByHandleW(handle.raw, buffer.as_mut_ptr(), buffer.len() as u32, 0)
        }
    } as usize;
    // Zero is an error. A larger value asks for a larger buffer.
    let path = buffer.get(..length).filter(|path| !path.is_empty())?;
    Some(PathBuf::from(OsString::from_wide(path)))
}

#[cfg(not(windows))]
pub(crate) fn open_volume_root(_path: &Path) -> Option<VolumeHandle> {
    None
}

#[cfg(not(windows))]
pub(crate) fn final_path(_path: &Path) -> Option<PathBuf> {
    None
}

#[cfg(not(windows))]
pub(crate) fn path_by_id(_volume: &VolumeHandle, _key: FileKey) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
pub fn query_usn_journal(
    handle: &VolumeHandle,
) -> Result<UsnJournalMetadata, VolumeDiscoveryError> {
    let mut raw = sys::UsnJournalDataV0::default();
    let mut bytes_returned = 0_u32;
    let out_len = std::mem::size_of::<sys::UsnJournalDataV0>();

    let ok = {
        // SAFETY: handle.raw is a valid handle owned by VolumeHandle. The input
        // buffer is null with zero length as required for FSCTL_QUERY_USN_JOURNAL.
        // raw is owned writable storage exactly sized for USN_JOURNAL_DATA_V0,
        // bytes_returned is writable DWORD storage, and no overlapped operation
        // is requested for this synchronous Phase 01 boundary.
        unsafe {
            sys::DeviceIoControl(
                handle.raw,
                sys::FSCTL_QUERY_USN_JOURNAL,
                std::ptr::null_mut(),
                0,
                std::ptr::addr_of_mut!(raw).cast(),
                out_len as u32,
                &mut bytes_returned,
                std::ptr::null_mut(),
            )
        }
    };

    if ok == 0 {
        return Err(last_win32_error(Win32Operation::QueryUsnJournal));
    }

    if (bytes_returned as usize) < out_len {
        return Err(VolumeDiscoveryError::BufferTooSmall {
            operation: Win32Operation::QueryUsnJournal,
            required: out_len,
            actual: bytes_returned as usize,
        });
    }

    Ok(UsnJournalMetadata::new(
        raw.usn_journal_id,
        raw.first_usn,
        raw.next_usn,
        raw.lowest_valid_usn,
        raw.max_usn,
        raw.maximum_size,
        raw.allocation_delta,
    ))
}

#[cfg(not(windows))]
pub fn query_usn_journal(
    _handle: &VolumeHandle,
) -> Result<UsnJournalMetadata, VolumeDiscoveryError> {
    Err(VolumeDiscoveryError::UnsupportedPlatform)
}

#[cfg(windows)]
pub fn enumerate_usn_data_batch(
    handle: &VolumeHandle,
    options: &UsnEnumerationOptions,
) -> Result<UsnEnumerationBatch, UsnEnumerationError> {
    options.validate()?;

    let mut input = sys::MftEnumDataV0 {
        start_file_reference_number: options.start_file_reference_number,
        low_usn: options.low_usn,
        high_usn: options.high_usn,
    };
    let mut output = vec![0_u8; options.output_buffer_size];
    let mut bytes_returned = 0_u32;

    let ok = {
        // SAFETY: handle.raw is owned by VolumeHandle and not exposed outside
        // this module. input is an owned MFT_ENUM_DATA_V0 value with the
        // documented fields for FSCTL_ENUM_USN_DATA. output is an owned,
        // writable byte buffer whose size is passed in bytes. bytes_returned is
        // writable DWORD storage, and this boundary uses synchronous I/O.
        unsafe {
            sys::DeviceIoControl(
                handle.raw,
                sys::FSCTL_ENUM_USN_DATA,
                std::ptr::addr_of_mut!(input).cast(),
                std::mem::size_of::<sys::MftEnumDataV0>() as u32,
                output.as_mut_ptr().cast(),
                output.len() as u32,
                &mut bytes_returned,
                std::ptr::null_mut(),
            )
        }
    };

    let returned_len = bytes_returned as usize;
    if returned_len > output.len() {
        return Err(VolumeDiscoveryError::BufferTooSmall {
            operation: Win32Operation::EnumUsnData,
            required: returned_len,
            actual: output.len(),
        }
        .into());
    }
    output.truncate(returned_len);

    if ok == 0 {
        let code = {
            // SAFETY: GetLastError has no preconditions and reads the
            // thread-local Win32 error from the DeviceIoControl failure above.
            unsafe { sys::GetLastError() }
        };

        return match code {
            sys::ERROR_MORE_DATA => parse_usn_enumeration_response(&output, true),
            sys::ERROR_INSUFFICIENT_BUFFER => Err(VolumeDiscoveryError::BufferTooSmall {
                operation: Win32Operation::EnumUsnData,
                required: ENUM_CONTINUATION_LEN,
                actual: output.len(),
            }
            .into()),
            _ => Err(UsnEnumerationError::from_win32(code)),
        };
    }

    parse_usn_enumeration_response(&output, false)
}

#[cfg(not(windows))]
pub fn enumerate_usn_data_batch(
    _handle: &VolumeHandle,
    _options: &UsnEnumerationOptions,
) -> Result<UsnEnumerationBatch, UsnEnumerationError> {
    Err(VolumeDiscoveryError::UnsupportedPlatform.into())
}

#[cfg(windows)]
pub fn read_usn_journal_batch(
    handle: &VolumeHandle,
    options: &UsnJournalReadOptions,
) -> Result<UsnJournalReadBatch, UsnJournalReadError> {
    read_journal(handle, options, sys::FSCTL_READ_USN_JOURNAL)
}

/// Like `read_usn_journal_batch`, but needs no administrator rights. Windows
/// leaves out the names.
#[cfg(windows)]
pub(crate) fn read_unprivileged_journal_batch(
    handle: &VolumeHandle,
    options: &UsnJournalReadOptions,
) -> Result<UsnJournalReadBatch, UsnJournalReadError> {
    read_journal(handle, options, sys::FSCTL_READ_UNPRIVILEGED_USN_JOURNAL)
}

#[cfg(not(windows))]
pub(crate) fn read_unprivileged_journal_batch(
    _handle: &VolumeHandle,
    _options: &UsnJournalReadOptions,
) -> Result<UsnJournalReadBatch, UsnJournalReadError> {
    Err(VolumeDiscoveryError::UnsupportedPlatform.into())
}

#[cfg(windows)]
fn read_journal(
    handle: &VolumeHandle,
    options: &UsnJournalReadOptions,
    control_code: u32,
) -> Result<UsnJournalReadBatch, UsnJournalReadError> {
    options.validate()?;

    let mut input = sys::ReadUsnJournalDataV0 {
        start_usn: options.start_usn,
        reason_mask: options.reason_mask,
        return_only_on_close: u32::from(options.return_only_on_close),
        timeout: options.timeout,
        bytes_to_wait_for: options.bytes_to_wait_for,
        usn_journal_id: options.journal_id,
    };
    let mut output = vec![0_u8; options.output_buffer_size];
    let mut bytes_returned = 0_u32;

    let ok = {
        // SAFETY: handle.raw is owned by VolumeHandle and not exposed outside
        // this module. input is an owned READ_USN_JOURNAL_DATA_V0 value with
        // documented fields for both journal read control codes. output is an owned,
        // writable byte buffer whose size is passed in bytes. bytes_returned is
        // writable DWORD storage, and this boundary uses synchronous I/O.
        unsafe {
            sys::DeviceIoControl(
                handle.raw,
                control_code,
                std::ptr::addr_of_mut!(input).cast(),
                std::mem::size_of::<sys::ReadUsnJournalDataV0>() as u32,
                output.as_mut_ptr().cast(),
                output.len() as u32,
                &mut bytes_returned,
                std::ptr::null_mut(),
            )
        }
    };

    let returned_len = bytes_returned as usize;
    if returned_len > output.len() {
        return Err(VolumeDiscoveryError::BufferTooSmall {
            operation: Win32Operation::ReadUsnJournal,
            required: returned_len,
            actual: output.len(),
        }
        .into());
    }
    output.truncate(returned_len);

    if ok == 0 {
        let code = {
            // SAFETY: GetLastError has no preconditions and reads the
            // thread-local Win32 error from the DeviceIoControl failure above.
            unsafe { sys::GetLastError() }
        };

        return match code {
            sys::ERROR_INSUFFICIENT_BUFFER => Err(VolumeDiscoveryError::BufferTooSmall {
                operation: Win32Operation::ReadUsnJournal,
                required: 8,
                actual: output.len(),
            }
            .into()),
            _ => Err(UsnJournalReadError::from_win32(code)),
        };
    }

    parse_usn_journal_read_response(&output)
}

#[cfg(not(windows))]
pub fn read_usn_journal_batch(
    _handle: &VolumeHandle,
    _options: &UsnJournalReadOptions,
) -> Result<UsnJournalReadBatch, UsnJournalReadError> {
    Err(VolumeDiscoveryError::UnsupportedPlatform.into())
}

fn parse_logical_drive_strings(buffer: &[u16]) -> Result<Vec<DriveRoot>, VolumeDiscoveryError> {
    let mut roots = Vec::new();

    for segment in buffer.split(|code_unit| *code_unit == 0) {
        if segment.is_empty() {
            continue;
        }

        let root = String::from_utf16(segment).map_err(|_| VolumeDiscoveryError::InvalidUtf16 {
            operation: Win32Operation::GetLogicalDriveStrings,
        })?;
        roots.push(DriveRoot::new(&root)?);
    }

    Ok(roots)
}

#[cfg(windows)]
fn last_win32_error(operation: Win32Operation) -> VolumeDiscoveryError {
    let code = {
        // SAFETY: GetLastError has no preconditions and returns the thread-local
        // Win32 error code from the immediately preceding failing API call.
        unsafe { sys::GetLastError() }
    };
    VolumeDiscoveryError::from_win32(operation, code)
}

#[cfg(windows)]
mod sys {
    use std::ffi::c_void;

    pub type Handle = *mut c_void;

    pub const GENERIC_READ: u32 = 0x8000_0000;
    pub const FILE_SHARE_READ: u32 = 0x0000_0001;
    pub const FILE_SHARE_WRITE: u32 = 0x0000_0002;
    pub const OPEN_EXISTING: u32 = 3;
    pub const FILE_ATTRIBUTE_NORMAL: u32 = 0x0000_0080;
    pub const FSCTL_QUERY_USN_JOURNAL: u32 = 0x0009_00F4;
    pub const FSCTL_ENUM_USN_DATA: u32 = 0x0009_00B3;
    pub const FSCTL_READ_USN_JOURNAL: u32 = 0x0009_00BB;
    pub const FSCTL_READ_UNPRIVILEGED_USN_JOURNAL: u32 = 0x0009_03AB;
    pub const FILE_READ_ATTRIBUTES: u32 = 0x0000_0080;
    pub const FILE_SHARE_ALL: u32 = 0x0000_0007;
    pub const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    pub const FILE_ID_TYPE: u32 = 0;
    pub const ERROR_INSUFFICIENT_BUFFER: u32 = 122;
    pub const ERROR_MORE_DATA: u32 = 234;

    /// `FILE_ID_DESCRIPTOR` with the 64-bit member of its 16-byte union.
    #[repr(C)]
    pub struct FileIdDescriptor {
        pub size: u32,
        pub kind: u32,
        pub id: u64,
        pub unused: u64,
    }

    #[repr(C)]
    pub struct MftEnumDataV0 {
        pub start_file_reference_number: u64,
        pub low_usn: i64,
        pub high_usn: i64,
    }

    #[repr(C)]
    pub struct ReadUsnJournalDataV0 {
        pub start_usn: i64,
        pub reason_mask: u32,
        pub return_only_on_close: u32,
        pub timeout: u64,
        pub bytes_to_wait_for: u64,
        pub usn_journal_id: u64,
    }

    #[repr(C)]
    #[derive(Default)]
    pub struct UsnJournalDataV0 {
        pub usn_journal_id: u64,
        pub first_usn: i64,
        pub next_usn: i64,
        pub lowest_valid_usn: i64,
        pub max_usn: i64,
        pub maximum_size: u64,
        pub allocation_delta: u64,
    }

    pub fn is_invalid_handle(handle: Handle) -> bool {
        handle == (-1_isize) as Handle
    }

    unsafe extern "system" {
        pub fn CreateFileW(
            lpFileName: *const u16,
            dwDesiredAccess: u32,
            dwShareMode: u32,
            lpSecurityAttributes: *mut c_void,
            dwCreationDisposition: u32,
            dwFlagsAndAttributes: u32,
            hTemplateFile: Handle,
        ) -> Handle;
        pub fn CloseHandle(hObject: Handle) -> i32;
        pub fn OpenFileById(
            hVolumeHint: Handle,
            lpFileId: *const FileIdDescriptor,
            dwDesiredAccess: u32,
            dwShareMode: u32,
            lpSecurityAttributes: *mut c_void,
            dwFlagsAndAttributes: u32,
        ) -> Handle;
        pub fn GetFinalPathNameByHandleW(
            hFile: Handle,
            lpszFilePath: *mut u16,
            cchFilePath: u32,
            dwFlags: u32,
        ) -> u32;
        pub fn DeviceIoControl(
            hDevice: Handle,
            dwIoControlCode: u32,
            lpInBuffer: *mut c_void,
            nInBufferSize: u32,
            lpOutBuffer: *mut c_void,
            nOutBufferSize: u32,
            lpBytesReturned: *mut u32,
            lpOverlapped: *mut c_void,
        ) -> i32;
        pub fn GetLogicalDriveStringsW(nBufferLength: u32, lpBuffer: *mut u16) -> u32;
        pub fn GetDriveTypeW(lpRootPathName: *const u16) -> u32;
        pub fn GetVolumeInformationW(
            lpRootPathName: *const u16,
            lpVolumeNameBuffer: *mut u16,
            nVolumeNameSize: u32,
            lpVolumeSerialNumber: *mut u32,
            lpMaximumComponentLength: *mut u32,
            lpFileSystemFlags: *mut u32,
            lpFileSystemNameBuffer: *mut u16,
            nFileSystemNameSize: u32,
        ) -> i32;
        pub fn GetLastError() -> u32;
    }
}
