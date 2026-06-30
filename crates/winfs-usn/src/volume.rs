const FILE_SUPPORTS_USN_JOURNAL_FLAG: u32 = 0x0200_0000;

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
    pub const fn supports_usn_journal(&self) -> bool {
        self.filesystem_flags & FILE_SUPPORTS_USN_JOURNAL_FLAG != 0
    }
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

/// Reason a discovered root is not a Phase 01 NTFS candidate.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum VolumeCandidateRejection {
    SkippedDriveType(DriveType),
    UnsupportedFilesystem(String),
}

/// Windows API operation used for stable error diagnostics.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Win32Operation {
    GetLogicalDriveStrings,
    GetVolumeInformation,
}

/// Stable error categories for the discovery/filesystem boundary.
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
    UnexpectedWin32 {
        operation: Win32Operation,
        code: u32,
    },
}

impl VolumeDiscoveryError {
    #[must_use]
    pub const fn from_win32(operation: Win32Operation, code: u32) -> Self {
        match code {
            5 => Self::AccessDenied { operation, code },
            32 => Self::SharingViolation { operation, code },
            3 | 21 => Self::OfflineOrNotReady { operation, code },
            _ => Self::UnexpectedWin32 { operation, code },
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
    unsafe extern "system" {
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
