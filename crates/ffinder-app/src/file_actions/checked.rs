//! Check every component before descending. Retain the handles until the
//! dependent operation ends. Never follow a final-component reparse point.
use super::{WindowsFileActions, last_error};
use ffinder_gui::{FileActions, FileStamp, Seen, validate_file_name};
use std::{
    fs::{File, FileTimes, OpenOptions},
    io,
    os::windows::{
        ffi::OsStrExt,
        fs::{FileTimesExt, MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::Path,
    time::{Duration, UNIX_EPOCH},
};
use windows_sys::Win32::Storage::FileSystem::*;

pub(super) use ffinder_gui::fold_name as fold;

const FLAGS: u32 =
    FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_BACKUP_SEMANTICS;
const UNSAFE_ATTRIBUTES: u32 = FILE_ATTRIBUTE_REPARSE_POINT
    | FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_RECALL_ON_OPEN
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
    | FILE_ATTRIBUTE_UNPINNED
    | FILE_ATTRIBUTE_DEVICE;

pub(crate) fn path_text(path: &Path) -> Result<&str, String> {
    let s = path.to_str().ok_or("Unsupported Unicode in path.")?;
    if !s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
        || s.as_bytes().get(1..3) != Some(b":\\")
        || s.encode_utf16().count() > 259
    {
        return Err("Choose a local drive path up to 259 UTF-16 units.".into());
    }
    if s.len() > 3 {
        for component in s[3..].split('\\') {
            validate_file_name(component)?;
        }
    }
    Ok(s)
}

pub(crate) fn user_path(path: &Path, stage: bool) -> Result<(), String> {
    let s = path_text(path)?;
    let temporary = path.file_name().and_then(|s| s.to_str()).is_some_and(|s| {
        s.to_ascii_lowercase()
            .strip_prefix(".ffinder-")
            .is_some_and(|suffix| {
                suffix
                    .get(..32)
                    .is_some_and(|id| id.bytes().all(|b| b.is_ascii_hexdigit()))
            })
    });
    if s.len() == 3 || (!stage && temporary) || in_private_data(path)? {
        return Err(PROTECTED.into());
    }
    Ok(())
}

const PROTECTED: &str = "Drive roots and FFinder data are protected.";

/// Whether the path is FFinder's data, inside it or one of its ancestors.
pub(crate) fn in_private_data(path: &Path) -> Result<bool, String> {
    let local = dirs::data_local_dir().ok_or("Cannot verify FFinder's private location.")?;
    let candidate = path.to_string_lossy().to_uppercase();
    let protected = [local.join("FFinder"), local.join(r"Programs\FFinder")];
    Ok(protected.iter().any(|dir| {
        let name = dir.to_string_lossy().to_uppercase();
        Path::new(&candidate).starts_with(&name) || Path::new(&name).starts_with(&candidate)
    }))
}

/// For the Recycle Bin, which also takes links, hard links, cloud files and
/// other file systems. Resolves the parent so an alias cannot name FFinder's
/// data. The last component is not followed.
pub(super) fn unprotected(path: &Path) -> Result<(), String> {
    let real = match (path.parent(), path.file_name()) {
        (Some(parent), Some(name)) => match std::fs::canonicalize(parent) {
            Ok(parent) => {
                let text = parent.to_string_lossy();
                Path::new(text.strip_prefix(r"\\?\").unwrap_or(&text)).join(name)
            }
            // A missing item is reported by the caller.
            Err(_) => path.to_owned(),
        },
        _ => return Err(PROTECTED.into()),
    };
    if in_private_data(path)? || in_private_data(&real)? {
        return Err(PROTECTED.into());
    }
    Ok(())
}

/// For the Recycle Bin, so without the limits of `stamp`: only what is there
/// now. An item that cannot be opened or numbered is unknown, not refused.
pub(super) fn seen(path: &Path) -> Result<Seen, String> {
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let file = match open(path, FILE_READ_ATTRIBUTES, share) {
        Ok(file) => file,
        Err(_) => {
            std::fs::symlink_metadata(path)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            return Ok(None);
        }
    };
    let directory = file.metadata().map_err(|e| e.to_string())?.is_dir();
    Ok(WindowsFileActions
        .identity(&file)
        .filter(|(volume, id)| *volume != 0 && *id != [0; 16])
        .map(|(volume, id)| (volume, id, directory)))
}

/// Every path still holds what was seen there.
pub(super) fn unchanged(items: &[(String, Seen)]) -> Result<(), String> {
    for (path, before) in items {
        if before.is_some() && seen(Path::new(path))? != *before {
            return Err(format!(
                "{path} was replaced after FFinder asked. Nothing was moved."
            ));
        }
    }
    Ok(())
}

pub(crate) fn stamp(file: &File) -> Result<FileStamp, String> {
    let m = file.metadata().map_err(|e| e.to_string())?;
    if m.file_attributes() & UNSAFE_ATTRIBUTES != 0 || !(m.is_dir() || m.is_file()) {
        return Err("Links, offline files and placeholders are unsupported.".into());
    }
    let (volume, id) = WindowsFileActions
        .identity(file)
        .ok_or("Cannot verify file identity.")?;
    if volume == 0 || id == [0; 16] || m.creation_time() == 0 {
        return Err("Unreliable file identity.".into());
    }
    Ok(FileStamp {
        volume,
        id,
        created: m.creation_time(),
        modified: m.last_write_time(),
        size: m.file_size(),
        directory: m.is_dir(),
    })
}

pub(crate) fn same_object(a: FileStamp, b: FileStamp) -> bool {
    a.volume == b.volume && a.id == b.id && a.created == b.created && a.directory == b.directory
}

/// NTFS name tunneling gives a file renamed onto a recently used name that
/// name's creation time. Put the reviewed one back. Needs
/// FILE_WRITE_ATTRIBUTES on the handle.
pub(super) fn keep_created(file: &File, expected: FileStamp) -> Result<(), String> {
    if stamp(file)?.created == expected.created {
        return Ok(());
    }
    // FILETIME counts 100 ns steps from 1601.
    let since_1601 = Duration::new(
        expected.created / 10_000_000,
        (expected.created % 10_000_000) as u32 * 100,
    );
    let created = UNIX_EPOCH - Duration::from_secs(11_644_473_600) + since_1601;
    file.set_times(FileTimes::new().set_created(created))
        .map_err(|e| format!("Cannot keep the creation date: {e}"))
}

pub(crate) fn exact(file: &File, path: &Path) -> Result<(), String> {
    let mut name = [0u16; 512];
    // SAFETY: name is writable for its stated capacity, file remains borrowed.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            name.as_mut_ptr(),
            name.len() as u32,
            0,
        )
    } as usize;
    if len == 0 || len >= name.len() {
        return Err(last_error("Cannot verify exact path"));
    }
    let actual = String::from_utf16(&name[..len]).map_err(|_| "Invalid Unicode path.")?;
    let actual = actual
        .strip_prefix(r"\\?\")
        .ok_or("Unsupported file location.")?;
    let requested = path_text(path)?;
    if !actual.eq_ignore_ascii_case(requested)
        || (!file.metadata().map_err(|e| e.to_string())?.is_dir()
            && Path::new(actual).file_name() != path.file_name())
    {
        return Err("Use the exact long file name shown on disk.".into());
    }
    Ok(())
}

pub(crate) fn pin_directory(path: &Path) -> Result<Vec<File>, String> {
    let s = path_text(path)?;
    let root = super::wide(&s[..3]);
    // SAFETY: root is a NUL-terminated drive root.
    if !matches!(unsafe { GetDriveTypeW(root.as_ptr()) }, 2 | 3) {
        return Err("Choose a local fixed or removable drive.".into());
    }
    let mut result = Vec::new();
    for dir in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let f = open(
            dir,
            FILE_READ_ATTRIBUTES | FILE_TRAVERSE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
        )
        .map_err(|e| format!("Cannot verify folder {}: {e}", dir.display()))?;
        if !stamp(&f)?.directory {
            return Err("Expected a directory.".into());
        }
        exact(&f, dir)?;
        if result.is_empty() {
            let mut fs = [0u16; 32];
            // SAFETY: the file is open and fs is the only requested output.
            let ok = unsafe {
                GetVolumeInformationByHandleW(
                    f.as_raw_handle(),
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    fs.as_mut_ptr(),
                    fs.len() as u32,
                )
            };
            if ok == 0 || !fs.starts_with(&[78, 84, 70, 83, 0]) {
                return Err("This operation needs a local NTFS volume.".into());
            }
        }
        result.push(f);
    }
    Ok(result)
}

fn open(path: &Path, access: u32, share: u32) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(access)
        .share_mode(share)
        .custom_flags(FLAGS)
        .open(path)
}

pub(crate) struct Item {
    pub file: File,
    pub stamp: FileStamp,
    pub parents: Vec<File>,
}

pub(crate) fn item(path: &Path, access: u32, stage: bool) -> Result<Item, String> {
    user_path(path, stage)?;
    let parents = pin_directory(path.parent().ok_or("Missing parent.")?)?;
    let share = if access == 0 {
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
    } else {
        FILE_SHARE_READ
    };
    let file = open(path, FILE_READ_ATTRIBUTES | access, share)
        .map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    let stamp = stamp(&file)?;
    exact(&file, path)?;
    Ok(Item {
        file,
        stamp,
        parents,
    })
}

pub(super) fn unique(file: &File) -> Result<(), String> {
    let mut info = FILE_STANDARD_INFO::default();
    // SAFETY: info is a correctly sized buffer for FileStandardInfo.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileStandardInfo,
            (&raw mut info).cast(),
            size_of::<FILE_STANDARD_INFO>() as u32,
        )
    };
    if ok == 0 || info.NumberOfLinks != 1 || info.DeletePending {
        return Err("Hard links and pending deletion are unsupported.".into());
    }
    Ok(())
}

/// Call with a pinned parent. Only the private record store permits replacement.
pub(crate) fn publish(file: &File, destination: &Path, replace: bool) -> Result<(), String> {
    path_text(destination)?;
    let name: Vec<u16> = destination.as_os_str().encode_wide().collect();
    // The UTF-16 limit above bounds this addition. Allocate an aligned block
    // including the trailing NUL for the variable length FILE_RENAME_INFO.
    let bytes = size_of::<FILE_RENAME_INFO>() + 2 * name.len();
    let mut storage = vec![0u64; bytes.div_ceil(8)];
    let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
    // SAFETY: storage has pointer alignment on Windows x64, includes the entire
    // name and remains alive for the synchronous call. RootDirectory is null.
    let ok = unsafe {
        (*info).Anonymous.ReplaceIfExists = replace;
        (*info).FileNameLength = (name.len() * 2) as u32;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            (&raw mut (*info).FileName).cast(),
            name.len(),
        );
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileRenameInfo,
            info.cast(),
            bytes as u32,
        )
    };
    if ok == 0 {
        return Err(last_error("Could not publish the file"));
    }
    Ok(())
}

/// Caller pins the parent. Missing leaf is the only negative answer accepted.
pub(crate) fn occupant(path: &Path) -> Result<Option<(FileStamp, String)>, String> {
    let file = match open(
        path,
        FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
    ) {
        Ok(file) => file,
        Err(e) if e.raw_os_error() == Some(2) => return Ok(None),
        Err(e) => return Err(format!("Cannot check {}: {e}", path.display())),
    };
    let stamp = stamp(&file)?;
    let mut name = [0u16; 512];
    // SAFETY: name is writable for its stated capacity, file remains borrowed.
    let len = unsafe {
        GetFinalPathNameByHandleW(
            file.as_raw_handle(),
            name.as_mut_ptr(),
            name.len() as u32,
            0,
        )
    } as usize;
    if len == 0 || len >= name.len() {
        return Err(last_error("Cannot verify exact path"));
    }
    let actual = String::from_utf16(&name[..len]).map_err(|_| "Invalid Unicode path.")?;
    let actual = actual
        .strip_prefix(r"\\?\")
        .ok_or("Unsupported file location.")?;
    let requested = path_text(path)?;
    if fold(actual) != fold(requested) {
        return Err("Use the long file name.".into());
    }
    let leaf = Path::new(actual)
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or("Missing name.")?;
    Ok(Some((
        stamp,
        path.with_file_name(leaf)
            .to_str()
            .ok_or("Invalid Unicode.")?
            .to_owned(),
    )))
}

/// Create a directory and acquire its non-delete-sharing handle in one call.
/// Reopening a newly created path by name would permit substitution.
pub(crate) fn create_directory(parent: &File, path: &Path) -> Result<File, String> {
    create_directory_with_access(parent, path, FILE_GENERIC_READ, false)
}

/// Create a private staging directory with `DELETE` access so it can be
/// published once via `FileRenameInfo` after all child handles are dropped.
pub(crate) fn create_stage_directory(parent: &File, path: &Path) -> Result<File, String> {
    create_directory_with_access(parent, path, DELETE | FILE_GENERIC_READ, true)
}

fn create_directory_with_access(
    parent: &File,
    path: &Path,
    access: u32,
    allow_stage_name: bool,
) -> Result<File, String> {
    use std::{
        os::windows::io::FromRawHandle,
        ptr::{null, null_mut},
    };
    use windows_sys::{
        Wdk::{
            Foundation::OBJECT_ATTRIBUTES,
            Storage::FileSystem::{
                FILE_CREATE, FILE_DIRECTORY_FILE, FILE_OPEN_REPARSE_POINT,
                FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
            },
        },
        Win32::{Foundation::UNICODE_STRING, System::IO::IO_STATUS_BLOCK},
    };
    if allow_stage_name {
        path_text(path)?;
        if in_private_data(path)? {
            return Err(PROTECTED.into());
        }
    } else {
        user_path(path, false)?;
    }
    let mut leaf: Vec<u16> = path
        .file_name()
        .ok_or("Missing directory name.")?
        .encode_wide()
        .collect();
    let bytes = (leaf.len() * 2) as u16;
    let mut name = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: leaf.as_mut_ptr(),
    };
    let attrs = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: &mut name,
        Attributes: 0x40, // OBJ_CASE_INSENSITIVE
        ..Default::default()
    };
    let mut status = IO_STATUS_BLOCK::default();
    let mut raw = null_mut();
    // SAFETY: all buffers and the parent remain live through this synchronous
    // request. The only name supplied is a single validated component.
    let result = unsafe {
        NtCreateFile(
            &mut raw,
            access,
            &attrs,
            &mut status,
            null(),
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            FILE_CREATE,
            FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
            null(),
            0,
        )
    };
    if result != 0 || raw.is_null() {
        return Err(format!(
            "Cannot create directory (Windows status {result:#x})."
        ));
    }
    // SAFETY: the successful call transfers one owned handle.
    let file = unsafe { File::from_raw_handle(raw) };
    exact(&file, path)?;
    if !stamp(&file)?.directory {
        return Err("Cannot verify new folder.".into());
    }
    Ok(file)
}

/// Create a regular file exclusively relative to an already-pinned parent
/// Create a new regular file relative to a pinned directory handle (never
/// following reparse points and never reopening by name). Shares write access
/// only for handle-relative `:Zone.Identifier:$DATA` attachment while keeping
/// `FILE_SHARE_DELETE` omitted so the file cannot be unlinked or replaced.
pub(crate) fn create_file_relative(parent: &File, path: &Path) -> Result<File, String> {
    create_file_relative_inner(parent, path, CreateMode::Zoned)
}

/// Create a private staging file exclusively relative to a pinned parent with
/// `DELETE` access and strict `FILE_SHARE_READ` (no external write or delete
/// sharing) before atomic no-replace publication or handle-based cleanup.
pub(crate) fn create_stage_file_relative(parent: &File, path: &Path) -> Result<File, String> {
    create_file_relative_inner(parent, path, CreateMode::StageExclusive)
}

/// Create a private staging file relative to a pinned parent that attaches
/// `:Zone.Identifier:$DATA` via the open handle before publication. NTFS
/// requires `FILE_SHARE_WRITE` symmetrically on both handles for relative stream
/// writes; `FILE_SHARE_DELETE` remains omitted so nothing can unlink/replace it.
pub(crate) fn create_zoned_stage_file_relative(parent: &File, path: &Path) -> Result<File, String> {
    create_file_relative_inner(parent, path, CreateMode::StageZoned)
}

#[derive(Clone, Copy)]
enum CreateMode {
    StageExclusive,
    StageZoned,
    Zoned,
}

fn create_file_relative_inner(
    parent: &File,
    path: &Path,
    mode: CreateMode,
) -> Result<File, String> {
    use std::{
        os::windows::io::FromRawHandle,
        ptr::{null, null_mut},
    };
    use windows_sys::{
        Wdk::{
            Foundation::OBJECT_ATTRIBUTES,
            Storage::FileSystem::{
                FILE_CREATE, FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile,
            },
        },
        Win32::{Foundation::UNICODE_STRING, System::IO::IO_STATUS_BLOCK},
    };
    const FILE_NON_DIRECTORY_FILE: u32 = 0x0000_0040;
    path_text(path)?;
    if in_private_data(path)? {
        return Err(PROTECTED.into());
    }
    let leaf_os = path.file_name().ok_or("Missing file name.")?;
    let leaf_str = leaf_os.to_str().ok_or("Invalid Unicode file name.")?;
    validate_file_name(leaf_str)?;
    let mut leaf: Vec<u16> = leaf_os.encode_wide().collect();
    let bytes = (leaf.len() * 2) as u16;
    let mut name = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: leaf.as_mut_ptr(),
    };
    let attrs = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: &mut name,
        Attributes: 0x40, // OBJ_CASE_INSENSITIVE
        ..Default::default()
    };
    let mut status = IO_STATUS_BLOCK::default();
    let mut raw = null_mut();
    let (access, share) = match mode {
        CreateMode::StageExclusive => (
            DELETE | FILE_GENERIC_READ | FILE_GENERIC_WRITE,
            FILE_SHARE_READ,
        ),
        CreateMode::StageZoned => (
            DELETE | FILE_GENERIC_READ | FILE_GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
        ),
        CreateMode::Zoned => (
            FILE_GENERIC_READ | FILE_GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
        ),
    };
    // SAFETY: buffers and pinned parent remain live through synchronous call.
    let result = unsafe {
        NtCreateFile(
            &mut raw,
            access,
            &attrs,
            &mut status,
            null(),
            FILE_ATTRIBUTE_NORMAL,
            share,
            FILE_CREATE,
            FILE_NON_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT,
            null(),
            0,
        )
    };
    if result != 0 || raw.is_null() {
        return Err("Could not create staged file exclusively.".into());
    }
    // SAFETY: single owned handle returned on success.
    let file = unsafe { File::from_raw_handle(raw) };
    if stamp(&file)?.directory {
        return Err("Staged entry unexpectedly resolved to a directory.".into());
    }
    Ok(file)
}

/// Opens a staged child entry solely to read its live attributes, `FileStamp`,
/// and link count without re-pinning an already-held `DELETE`-access staging root.
pub(crate) fn inspect_staged_entry(path: &Path) -> Result<(File, FileStamp), String> {
    let file = open(
        path,
        FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
    )
    .map_err(|_| "Could not open staged entry for verification.".to_owned())?;
    let st = stamp(&file)?;
    Ok((file, st))
}

/// Opens an owned staged file/directory with `DELETE` access and no
/// write/delete sharing, verifying `same_object` and type on the live handle.
pub(crate) fn open_owned_for_delete(
    path: &Path,
    expected: FileStamp,
    is_dir: bool,
) -> Result<File, String> {
    let file = open(path, DELETE | FILE_READ_ATTRIBUTES, FILE_SHARE_READ)
        .map_err(|_| "Could not open staged entry safely for cleanup.".to_owned())?;
    let current = stamp(&file)?;
    if current.directory != is_dir || !same_object(current, expected) {
        return Err("Staged entry identity changed before cleanup.".into());
    }
    Ok(file)
}

/// Marks a still-open handle for deletion without reopening by path.
pub(crate) fn delete_by_handle(file: &File) -> Result<(), String> {
    #[repr(C)]
    struct FileDispositionInfo {
        delete_file: u8,
    }
    let info = FileDispositionInfo { delete_file: 1 };
    // SAFETY: valid owned handle and properly sized FileDispositionInfo buffer.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&raw const info).cast(),
            size_of::<FileDispositionInfo>() as u32,
        )
    };
    if ok == 0 {
        return Err("Could not remove owned staged entry.".into());
    }
    Ok(())
}

/// Reads the NTFS `:Zone.Identifier:$DATA` alternate data stream relative to an
/// already-open verified file handle (never reopens by path or hits MAX_PATH).
/// Returns `Ok(None)` only when the stream is absent (`STATUS_OBJECT_NAME_NOT_FOUND`).
pub(crate) fn read_zone_identifier(file: &File) -> Result<Option<Vec<u8>>, String> {
    use std::io::Read;
    use std::os::windows::io::FromRawHandle;
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Wdk::{
            Foundation::OBJECT_ATTRIBUTES,
            Storage::FileSystem::{FILE_OPEN, FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile},
        },
        Win32::{Foundation::UNICODE_STRING, System::IO::IO_STATUS_BLOCK},
    };
    const MAX_ZONE_BYTES: usize = 64 * 1024;
    const FILE_NON_DIRECTORY_FILE: u32 = 0x0000_0040;
    const FILE_READ_DATA: u32 = 0x0000_0001;
    const FILE_READ_EA: u32 = 0x0000_0008;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const STATUS_OBJECT_NAME_NOT_FOUND: i32 = 0xC000_0034_u32 as i32;
    let mut stream_name: Vec<u16> = ":Zone.Identifier:$DATA".encode_utf16().collect();
    let bytes = (stream_name.len() * 2) as u16;
    let mut name = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: stream_name.as_mut_ptr(),
    };
    let attrs = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: file.as_raw_handle(),
        ObjectName: &mut name,
        Attributes: 0x40, // OBJ_CASE_INSENSITIVE
        ..Default::default()
    };
    let mut status = IO_STATUS_BLOCK::default();
    let mut raw = null_mut();
    // SAFETY: stream opened relative to borrowed open regular file handle.
    let result = unsafe {
        NtCreateFile(
            &mut raw,
            FILE_READ_DATA | FILE_READ_EA | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            &attrs,
            &mut status,
            null(),
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            FILE_OPEN,
            FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT,
            null(),
            0,
        )
    };
    if result == STATUS_OBJECT_NAME_NOT_FOUND {
        return Ok(None);
    }
    if result != 0 || raw.is_null() {
        return Err("Archive origin metadata could not be read safely.".into());
    }
    // SAFETY: owned handle from successful NtCreateFile.
    let mut stream = unsafe { File::from_raw_handle(raw) };
    let mut data = Vec::new();
    (&mut stream)
        .take(MAX_ZONE_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| "Archive origin metadata could not be read safely.".to_owned())?;
    if data.len() > MAX_ZONE_BYTES {
        return Err("Archive origin metadata exceeds the 64 KiB safety limit.".into());
    }
    Ok(Some(data))
}

/// Writes captured `:Zone.Identifier` bytes directly onto an already-open
/// extracted regular file handle (no path reopening).
pub(crate) fn write_zone_identifier(file: &File, zone: &[u8]) -> Result<(), String> {
    use std::io::Write;
    use std::os::windows::io::FromRawHandle;
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Wdk::{
            Foundation::OBJECT_ATTRIBUTES,
            Storage::FileSystem::{FILE_SYNCHRONOUS_IO_NONALERT, NtCreateFile},
        },
        Win32::{Foundation::UNICODE_STRING, System::IO::IO_STATUS_BLOCK},
    };
    const FILE_OVERWRITE_IF: u32 = 0x0000_0005;
    const FILE_NON_DIRECTORY_FILE: u32 = 0x0000_0040;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const FILE_WRITE_DATA: u32 = 0x0000_0002;
    const FILE_WRITE_ATTRIBUTES: u32 = 0x0000_0100;
    const FILE_WRITE_EA: u32 = 0x0000_0010;
    const FILE_APPEND_DATA: u32 = 0x0000_0004;
    let mut stream_name: Vec<u16> = ":Zone.Identifier:$DATA".encode_utf16().collect();
    let bytes = (stream_name.len() * 2) as u16;
    let mut name = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: stream_name.as_mut_ptr(),
    };
    let attrs = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: file.as_raw_handle(),
        ObjectName: &mut name,
        Attributes: 0x40, // OBJ_CASE_INSENSITIVE
        ..Default::default()
    };
    let mut status = IO_STATUS_BLOCK::default();
    let mut raw = null_mut();
    // SAFETY: stream opened relative to borrowed open regular file handle.
    let result = unsafe {
        NtCreateFile(
            &mut raw,
            FILE_WRITE_DATA
                | FILE_APPEND_DATA
                | FILE_WRITE_EA
                | FILE_WRITE_ATTRIBUTES
                | SYNCHRONIZE,
            &attrs,
            &mut status,
            null(),
            FILE_ATTRIBUTE_NORMAL,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_OVERWRITE_IF,
            FILE_NON_DIRECTORY_FILE | FILE_SYNCHRONOUS_IO_NONALERT,
            null(),
            0,
        )
    };
    if result != 0 || raw.is_null() {
        return Err("Could not propagate archive origin restrictions.".into());
    }
    // SAFETY: single owned handle returned by NtCreateFile.
    let mut stream = unsafe { File::from_raw_handle(raw) };
    stream
        .write_all(zone)
        .and_then(|_| stream.flush())
        .map_err(|_| "Could not propagate archive origin restrictions.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn protects_local_data_and_ancestors_but_allows_user_projects() {
        let local = dirs::data_local_dir().unwrap();
        for path in [
            local.clone(),
            local.join("FFinder"),
            local.join(r"FFINDER\Tools\undo.bin"),
            local.join(r"Programs\FFinder\bin\ffinder.exe"),
        ] {
            assert!(user_path(&path, false).is_err());
        }
        let root = tempfile::tempdir().unwrap();
        assert!(user_path(&root.path().join(r"FFinder\file.ffprofile"), false).is_ok());
        assert!(
            user_path(
                &root
                    .path()
                    .join(".ffinder-1234567890abcdef1234567890abcdef-1"),
                false
            )
            .is_err()
        );
    }

    #[test]
    fn recycling_allows_links_but_never_private_data() {
        let local = dirs::data_local_dir().unwrap();
        for path in [
            local.clone(),
            local.join("FFinder"),
            local.join(r"FFinder\collections"),
        ] {
            assert!(unprotected(&path).is_err(), "{}", path.display());
        }
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("A"), b"1").unwrap();
        fs::hard_link(root.path().join("A"), root.path().join("B")).unwrap();
        assert!(unprotected(&root.path().join("B")).is_ok());
    }

    #[test]
    fn recycling_refuses_what_was_replaced_after_the_question() {
        let root = tempfile::tempdir().unwrap();
        let [file, folder, away, linked] =
            ["file", "folder", "away", "linked"].map(|name| root.path().join(name));
        fs::write(&file, b"1").unwrap();
        fs::create_dir(&folder).unwrap();
        let note = |path: &Path| {
            let found = seen(path).unwrap();
            assert!(found.is_some());
            [(path.to_str().unwrap().to_owned(), found)]
        };

        // Edits, other names, changed contents and links stay the same item.
        let (before_file, before_folder) = (note(&file), note(&folder));
        fs::write(&file, b"edited in place").unwrap();
        fs::hard_link(&file, &linked).unwrap();
        fs::write(folder.join("new"), b"1").unwrap();
        unchanged(&before_file).unwrap();
        unchanged(&before_folder).unwrap();
        let junction = root.path().join("junction");
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&junction, &folder])
            .output()
            .unwrap();
        assert!(made.status.success());
        let before_junction = note(&junction);
        assert_ne!(before_junction[0].1, before_folder[0].1, "not followed");
        unchanged(&before_junction).unwrap();

        fs::rename(&file, &away).unwrap();
        assert!(unchanged(&before_file).is_err(), "missing");
        fs::write(&file, b"another").unwrap();
        assert!(unchanged(&before_file).is_err(), "replaced");
        fs::rename(&folder, root.path().join("old")).unwrap();
        fs::create_dir(&folder).unwrap();
        assert!(unchanged(&before_folder).is_err(), "folder replaced");

        assert!(seen(&root.path().join("missing")).is_err());
    }

    #[test]
    fn checked_parent_blocks_substitution_and_no_replace_is_authoritative() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("test");
        fs::create_dir(&dir).unwrap();
        let pins = pin_directory(&dir).unwrap();
        assert!(fs::rename(&dir, root.path().join("other")).is_err());
        let target = dir.join("conflict");
        fs::write(&target, b"preserve").unwrap();
        let source = dir.join("first");
        fs::write(&source, b"first").unwrap();
        let file = std::fs::OpenOptions::new()
            .access_mode(DELETE | FILE_READ_ATTRIBUTES)
            .open(&source)
            .unwrap();
        assert!(publish(&file, &target, false).is_err());
        assert_eq!(fs::read(&target).unwrap(), b"preserve");
        let empty = dir.join("new");
        publish(&file, &empty, false).unwrap();
        assert_eq!(fs::read(&empty).unwrap(), b"first");
        drop(pins);
    }

    #[test]
    fn junction_swap_and_reparse_ancestors_are_rejected() {
        let root = tempfile::tempdir().unwrap();
        let target = root.path().join("target");
        let junction = root.path().join("junction");
        fs::create_dir(&target).unwrap();
        fs::write(target.join("file.txt"), b"data").unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&junction, &target])
            .output()
            .unwrap();
        assert!(made.status.success());
        assert!(item(&junction, 0, false).is_err(), "junction leaf");
        assert!(pin_directory(&junction).is_err(), "junction parent");
        assert!(
            item(&junction.join("file.txt"), FILE_GENERIC_READ, false).is_err(),
            "junction ancestor"
        );
    }

    #[test]
    fn denied_open_reports_access_error_without_fallback() {
        let root = tempfile::tempdir().unwrap();
        let locked = root.path().join("exclusive.txt");
        fs::write(&locked, b"locked").unwrap();
        let holder = OpenOptions::new()
            .read(true)
            .write(true)
            .share_mode(0)
            .open(&locked)
            .unwrap();
        let err = item(&locked, FILE_GENERIC_READ, false).err().unwrap();
        assert!(
            err.contains("os error 32") || err.to_lowercase().contains("used by another process"),
            "{err}"
        );
        drop(holder);

        let denied = root.path().join("denied.txt");
        fs::write(&denied, b"secret").unwrap();
        let sid = ffinder_ipc::current_process_user_sid().unwrap();
        let user = format!("*{sid}");
        struct ResetAcl<'a> {
            path: &'a Path,
        }
        impl Drop for ResetAcl<'_> {
            fn drop(&mut self) {
                let status = std::process::Command::new("icacls")
                    .arg(self.path)
                    .arg("/reset")
                    .output()
                    .expect("icacls reset");
                assert!(status.status.success(), "icacls /reset failed: {status:?}");
            }
        }
        let applied = std::process::Command::new("icacls")
            .arg(&denied)
            .args(["/deny", &format!("{user}:(R)")])
            .output()
            .unwrap();
        assert!(applied.status.success());
        let _restore = ResetAcl { path: &denied };
        let err = item(&denied, FILE_GENERIC_READ, false).err().unwrap();
        assert!(
            err.contains("os error 5") || err.to_lowercase().contains("access is denied"),
            "{err}"
        );
    }

    #[test]
    fn offline_and_placeholder_attributes_are_rejected_without_recall() {
        for flag in [
            FILE_ATTRIBUTE_REPARSE_POINT,
            FILE_ATTRIBUTE_OFFLINE,
            FILE_ATTRIBUTE_RECALL_ON_OPEN,
            FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS,
            FILE_ATTRIBUTE_UNPINNED,
            FILE_ATTRIBUTE_DEVICE,
        ] {
            assert!(flag & UNSAFE_ATTRIBUTES != 0);
        }
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("placeholder.txt");
        fs::write(&path, b"offline").unwrap();
        let wide_path = super::super::wide(path.to_str().unwrap());
        struct RestoreAttr(Vec<u16>, u32);
        impl Drop for RestoreAttr {
            fn drop(&mut self) {
                // SAFETY: NUL-terminated path lives across call.
                let ok = unsafe { SetFileAttributesW(self.0.as_ptr(), self.1) };
                assert_ne!(ok, 0, "SetFileAttributesW restore failed");
            }
        }
        // SAFETY: NUL-terminated path lives across call.
        let prev = unsafe { GetFileAttributesW(wide_path.as_ptr()) };
        assert_ne!(prev, INVALID_FILE_ATTRIBUTES);
        // SAFETY: NUL-terminated path lives across call.
        assert_ne!(
            unsafe { SetFileAttributesW(wide_path.as_ptr(), prev | FILE_ATTRIBUTE_OFFLINE) },
            0
        );
        let _restore = RestoreAttr(wide_path, prev);
        let err = item(&path, FILE_GENERIC_READ, false).err().unwrap();
        assert!(err.to_lowercase().contains("offline"), "{err}");
    }
}
