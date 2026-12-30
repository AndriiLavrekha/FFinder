//! Private per-user metadata (ADR 0014). Pin the local directory chain and
//! validate security on the same handles used for locking, reading and staging.
//! Callers hold a stable sibling lock across the entire read/edit/write.
use super::{Defer, checked, wide};
use ffinder_user_profile::collections::{Catalog, Edit, MAX_BYTES};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_SHARING_VIOLATION, INVALID_HANDLE_VALUE,
    LocalFree,
};
use windows_sys::Win32::Security::{
    Authorization::{
        ConvertSecurityDescriptorToStringSecurityDescriptorW,
        ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
        SE_FILE_OBJECT,
    },
    DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR,
    SECURITY_ATTRIBUTES,
};
use windows_sys::Win32::Storage::FileSystem::*;
use windows_sys::Win32::System::Com::CoCreateGuid;
use windows_sys::core::GUID;

const SECURITY: u32 = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
const UNSAFE_STORE: &str =
    "Cannot verify private local storage. Check the directory and its permissions.";

pub(crate) fn access_providers(
    edit: Option<ffinder_user_profile::providers::ProviderStore>,
) -> Result<ffinder_user_profile::providers::ProviderStore, String> {
    TrustedStore::open()?.providers(edit)
}

pub(crate) fn access_launcher(
    edit: Option<ffinder_user_profile::launcher::ShortcutMode>,
) -> Result<
    (
        ffinder_user_profile::launcher::ShortcutMode,
        Option<&'static str>,
    ),
    String,
> {
    TrustedStore::open()?.launcher_mode(edit)
}

pub(crate) fn access_tags_read_only() -> Result<ffinder_user_profile::tags::TagCatalog, String> {
    let Some(store) = TrustedStore::open_existing()? else {
        return Ok(ffinder_user_profile::tags::TagCatalog::default());
    };
    Ok(store
        .read("tags")?
        .as_deref()
        .map(ffinder_user_profile::tags::TagCatalog::decode)
        .transpose()?
        .unwrap_or_default())
}

pub(crate) fn access_tags(
    edit: Option<ffinder_user_profile::tags::TagEdit>,
) -> Result<ffinder_user_profile::tags::TagCatalog, String> {
    TrustedStore::open()?.tags(edit)
}

pub(super) fn access(edit: Option<Edit>) -> Result<Catalog, String> {
    TrustedStore::open()?.collections(edit)
}

pub(super) fn guid() -> Result<u128, String> {
    let mut id = GUID::from_u128(0);
    // SAFETY: the initialized GUID is writable through this call.
    if unsafe { CoCreateGuid(&mut id) } < 0 {
        return Err("Cannot allocate a unique record ID.".into());
    }
    Ok((u128::from(id.data1) << 96)
        | (u128::from(id.data2) << 80)
        | (u128::from(id.data3) << 64)
        | u128::from(u64::from_be_bytes(id.data4)))
}

struct Descriptor(PSECURITY_DESCRIPTOR);
impl Drop for Descriptor {
    fn drop(&mut self) {
        // SAFETY: each descriptor is allocated by Win32 and owned exactly once.
        unsafe { LocalFree(self.0) };
    }
}
impl Descriptor {
    fn private() -> Result<Self, String> {
        let sid = ffinder_ipc::current_process_user_sid().map_err(|_| UNSAFE_STORE)?;
        let text = wide(&format!("O:{sid}D:P(A;;FA;;;{sid})"));
        let mut sd = null_mut();
        // SAFETY: text is terminated, sd receives the new allocation.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                SDDL_REVISION_1,
                &mut sd,
                null_mut(),
            )
        } == 0
        {
            return Err(UNSAFE_STORE.into());
        }
        Ok(Self(sd))
    }

    fn attrs(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }

    fn for_file(file: &File) -> Result<Self, String> {
        let mut sd = null_mut();
        // SAFETY: file is live. Only the complete security descriptor is requested.
        if unsafe {
            GetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                SECURITY,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                &mut sd,
            )
        } != 0
        {
            return Err(UNSAFE_STORE.into());
        }
        Ok(Self(sd))
    }

    /// Convert both descriptors through the same Win32 formatter. Compare the
    /// entire protected ACL and owner, including every extra or inherited ACE.
    fn formatted(&self) -> Result<Vec<u16>, String> {
        let mut data = null_mut();
        let mut len = 0;
        // SAFETY: the descriptor is live and both output pointers are writable.
        if unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                self.0,
                SDDL_REVISION_1,
                SECURITY,
                &mut data,
                &mut len,
            )
        } == 0
        {
            return Err(UNSAFE_STORE.into());
        }
        // SAFETY: the formatter returned len UTF-16 units. Copy before LocalFree.
        let _free = Defer(|| unsafe {
            LocalFree(data.cast());
        });
        Ok(unsafe { std::slice::from_raw_parts(data, len as usize) }.to_vec())
    }
}

pub(crate) struct TrustedStore {
    directory: PathBuf,
    _pins: Vec<File>,
    security: Descriptor,
    expected: Vec<u16>,
}

/// Retries for half a second. Not for locks: a busy lock must answer at once.
fn patient<T>(mut work: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    let start = std::time::Instant::now();
    loop {
        match work() {
            Err(_) if start.elapsed() < std::time::Duration::from_millis(500) => {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            result => return result,
        }
    }
}

fn name_wide(path: &Path) -> Result<Vec<u16>, String> {
    let name = path.to_str().ok_or(UNSAFE_STORE)?;
    if name.contains('\0') {
        return Err(UNSAFE_STORE.into());
    }
    Ok(wide(name))
}

#[cfg(test)]
thread_local! {
    /// Countdown (0 = disabled, N = fail on Nth write with ERROR_DISK_FULL).
    pub(super) static SIMULATE_DISK_FULL: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl TrustedStore {
    /// Opens an existing `Tools` store strictly read-only without creating any
    /// directories or lock files. Returns `Ok(None)` when absent.
    pub(crate) fn open_existing() -> Result<Option<Self>, String> {
        let local = dirs::data_local_dir().ok_or(UNSAFE_STORE)?;
        let home = dirs::home_dir().ok_or(UNSAFE_STORE)?;
        if !local
            .as_os_str()
            .eq_ignore_ascii_case(home.join("AppData").join("Local").as_os_str())
        {
            return Err(UNSAFE_STORE.into());
        }
        let dir = local.join("FFinder").join("Tools");
        if !dir.exists() {
            return Ok(None);
        }
        let pins = checked::pin_directory(&dir)?;
        let security = Descriptor::private()?;
        let expected = security.formatted()?;
        let store = Self {
            directory: dir,
            _pins: pins,
            security,
            expected,
        };
        store.check_directory()?;
        Ok(Some(store))
    }

    pub(crate) fn open() -> Result<Self, String> {
        let local = dirs::data_local_dir().ok_or(UNSAFE_STORE)?;
        let home = dirs::home_dir().ok_or(UNSAFE_STORE)?;
        if !local
            .as_os_str()
            .eq_ignore_ascii_case(home.join("AppData").join("Local").as_os_str())
        {
            return Err(UNSAFE_STORE.into());
        }
        let _parents = checked::pin_directory(&local)?;
        let root = local.join("FFinder");
        match std::fs::create_dir(&root) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
        Self::at(&root.join("Tools"))
    }

    pub(crate) fn at(dir: &Path) -> Result<Self, String> {
        let _parents = checked::pin_directory(dir.parent().ok_or(UNSAFE_STORE)?)?;
        let security = Descriptor::private()?;
        let expected = security.formatted()?;
        let path = name_wide(dir)?;
        // SAFETY: path is terminated and attributes borrow the live descriptor.
        if unsafe { CreateDirectoryW(path.as_ptr(), &security.attrs()) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
                return Err(error.to_string());
            }
        }
        let pins = checked::pin_directory(dir)?;
        let store = Self {
            directory: dir.to_owned(),
            _pins: pins,
            security,
            expected,
        };
        store.check_directory()?;
        Ok(store)
    }

    pub(super) fn directory(&self) -> &Path {
        &self.directory
    }

    fn check_directory(&self) -> Result<(), String> {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = File::options()
            .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(
                FILE_FLAG_BACKUP_SEMANTICS
                    | FILE_FLAG_OPEN_REPARSE_POINT
                    | FILE_FLAG_OPEN_NO_RECALL,
            )
            .open(&self.directory)
            .map_err(|e| e.to_string())?;
        self.validate(&dir, true)
    }

    fn validate(&self, file: &File, directory: bool) -> Result<(), String> {
        if checked::stamp(file)?.directory != directory
            || Descriptor::for_file(file)?.formatted()? != self.expected
        {
            return Err(UNSAFE_STORE.into());
        }
        if !directory {
            checked::unique(file)?;
        }
        Ok(())
    }

    fn file(&self, name: &str, mode: u32) -> Result<Option<File>, String> {
        if name.is_empty()
            || name.ends_with('.')
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
        {
            return Err(UNSAFE_STORE.into());
        }
        self.check_directory()?;
        let path = name_wide(&self.directory.join(name))?;
        let access = FILE_GENERIC_READ
            | match mode {
                CREATE_NEW => FILE_GENERIC_WRITE | DELETE,
                OPEN_ALWAYS => FILE_GENERIC_WRITE,
                _ => 0,
            };
        // SAFETY: terminated path, non-inheritable descriptor and valid flags.
        // Zero share mode makes the existing lock name exclusive without waiting.
        let raw = unsafe {
            CreateFileW(
                path.as_ptr(),
                access,
                0,
                &self.security.attrs(),
                mode,
                FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL,
                null_mut(),
            )
        };
        if raw == INVALID_HANDLE_VALUE {
            let error = io::Error::last_os_error();
            return match error.raw_os_error().map(|n| n as u32) {
                Some(ERROR_FILE_NOT_FOUND) if mode == OPEN_EXISTING => Ok(None),
                Some(ERROR_SHARING_VIOLATION) => Err("Storage is busy. Try again.".into()),
                _ => Err(error.to_string()),
            };
        }
        // SAFETY: ownership of the successful CreateFileW handle transfers once.
        let file = unsafe { File::from_raw_handle(raw) };
        self.validate(&file, false)?;
        checked::exact(&file, &self.directory.join(name))?;
        Ok(Some(file))
    }

    pub(super) fn lock(&self, name: &str) -> Result<File, String> {
        self.file(name, OPEN_ALWAYS)?
            .ok_or_else(|| UNSAFE_STORE.into())
    }

    pub(super) fn read(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        patient(|| self.read_once(name))
    }

    fn read_once(&self, name: &str) -> Result<Option<Vec<u8>>, String> {
        let Some(file) = self.file(name, OPEN_EXISTING)? else {
            return Ok(None);
        };
        let mut bytes = Vec::new();
        (&file)
            .take(MAX_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > MAX_BYTES {
            return Err("Record exceeds 16 MiB.".into());
        }
        self.validate(&file, false)?;
        Ok(Some(bytes))
    }

    pub(super) fn write(&self, name: &str, bytes: &[u8]) -> Result<(), String> {
        if bytes.len() > MAX_BYTES {
            return Err("Record exceeds 16 MiB.".into());
        }
        let temp = format!("write-{:032x}.tmp", guid()?);
        let mut file = self.file(&temp, CREATE_NEW)?.ok_or(UNSAFE_STORE)?;
        let outcome = (|| {
            #[cfg(test)]
            {
                let left = SIMULATE_DISK_FULL.get();
                if left > 0 {
                    SIMULATE_DISK_FULL.set(left - 1);
                    if left == 1 {
                        return Err(io::Error::from_raw_os_error(112).to_string());
                    }
                }
            }
            file.write_all(bytes)
                .and_then(|_| file.sync_all())
                .map_err(|e| e.to_string())?;
            self.validate(&file, false)?;
            patient(|| {
                let replace = self.file(name, OPEN_EXISTING)?.is_some();
                checked::publish(&file, &self.directory.join(name), replace)
            })
        })();
        if let Err(reason) = outcome {
            let remove = FILE_DISPOSITION_INFO { DeleteFile: true };
            // SAFETY: mark only our exclusive, newly created staging handle.
            if unsafe {
                SetFileInformationByHandle(
                    file.as_raw_handle(),
                    FileDispositionInfo,
                    (&raw const remove).cast(),
                    size_of::<FILE_DISPOSITION_INFO>() as u32,
                )
            } == 0
            {
                return Err(format!(
                    "{reason} Could not remove temporary record {temp}."
                ));
            }
            return Err(reason);
        }
        Ok(())
    }

    pub(crate) fn providers(
        &self,
        edit: Option<ffinder_user_profile::providers::ProviderStore>,
    ) -> Result<ffinder_user_profile::providers::ProviderStore, String> {
        let _guard = self.lock("providers.lock")?;
        let store = self
            .read("providers")?
            .as_deref()
            .map(ffinder_user_profile::providers::ProviderStore::decode)
            .transpose()?
            .unwrap_or_default();
        let Some(next) = edit else {
            return Ok(store);
        };
        let expected_rev = store
            .revision
            .checked_add(1)
            .ok_or("Provider store revision overflow.")?;
        if next.revision != expected_rev {
            return Err("Provider store revision changed concurrently; retry.".into());
        }
        let encoded = next.encode()?;
        self.write("providers", &encoded)?;
        Ok(next)
    }

    pub(crate) fn launcher_mode(
        &self,
        edit: Option<ffinder_user_profile::launcher::ShortcutMode>,
    ) -> Result<
        (
            ffinder_user_profile::launcher::ShortcutMode,
            Option<&'static str>,
        ),
        String,
    > {
        use ffinder_user_profile::launcher::ShortcutMode;
        let _guard = self.lock("launcher.lock")?;
        if let Some(mode) = edit {
            self.write("launcher", &mode.encode())?;
            return Ok((mode, None));
        }
        match self.read("launcher")? {
            None => Ok((ShortcutMode::FullSearch, None)),
            Some(bytes) => match ShortcutMode::decode(&bytes) {
                Ok(mode) => Ok((mode, None)),
                Err(_) => Ok((
                    ShortcutMode::FullSearch,
                    Some(
                        "Launcher mode file is unreadable or from a newer version; using full search.",
                    ),
                )),
            },
        }
    }

    fn tags(
        &self,
        edit: Option<ffinder_user_profile::tags::TagEdit>,
    ) -> Result<ffinder_user_profile::tags::TagCatalog, String> {
        let _guard = self.lock("tags.lock")?;
        let catalog = self
            .read("tags")?
            .as_deref()
            .map(ffinder_user_profile::tags::TagCatalog::decode)
            .transpose()?
            .unwrap_or_default();
        let Some(edit) = edit else {
            return Ok(catalog);
        };
        let updated = catalog.apply(edit, guid()?)?;
        self.write("tags", &updated.encode()?)?;
        Ok(updated)
    }

    fn collections(&self, edit: Option<Edit>) -> Result<Catalog, String> {
        let _guard = self.lock("collections.lock")?;
        let catalog = self
            .read("collections")?
            .as_deref()
            .map(Catalog::decode)
            .transpose()?
            .unwrap_or_default();
        let Some(edit) = edit else { return Ok(catalog) };
        let updated = catalog.apply(edit, guid()?)?;
        self.write("collections", &updated.encode()?)?;
        Ok(updated)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffinder_user_profile::collections::{Action, Item};
    use std::fs;

    #[test]
    fn locked_or_corrupt_data_stays_intact() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Tools");
        let store = TrustedStore::at(&dir).unwrap();
        store.write("collections", b"unknown").unwrap();
        let locked = store.file("collections", OPEN_EXISTING).unwrap().unwrap();
        assert!(store.write("collections", b"new").is_err());
        drop(locked);
        let empty = Catalog::default();
        let save = empty.edit(Action::Save(
            "new".into(),
            vec![Item {
                path: r"C:\file".into(),
                stamp: None,
            }],
        ));
        assert!(store.collections(Some(save)).is_err());
        assert_eq!(store.read("collections").unwrap().unwrap(), b"unknown");
        assert!(
            fs::read_dir(dir).unwrap().all(|e| !e
                .unwrap()
                .file_name()
                .to_string_lossy()
                .ends_with(".tmp"))
        );
    }

    #[test]
    fn concurrent_clear_and_save_never_merge_stale_snapshots() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Tools");
        let store = TrustedStore::at(&dir).unwrap();
        let empty = Catalog::default();
        let save = |name: &str| {
            Action::Save(
                name.into(),
                vec![Item {
                    path: r"C:\file".into(),
                    stamp: None,
                }],
            )
        };
        let catalog = store.collections(Some(empty.edit(save("A")))).unwrap();
        let barrier = std::sync::Barrier::new(2);
        let run = |edit| {
            let other = TrustedStore::at(&dir).unwrap();
            barrier.wait();
            other.collections(Some(edit))
        };
        let (one, two) = std::thread::scope(|s| {
            let a = s.spawn(|| run(catalog.edit(Action::Clear)));
            let b = s.spawn(|| run(catalog.edit(save("B"))));
            (a.join().unwrap(), b.join().unwrap())
        });
        assert_ne!(one.is_ok(), two.is_ok());
        let final_state = store.collections(None).unwrap();
        assert_eq!(final_state, one.or(two).unwrap());
    }

    #[test]
    fn a_record_held_for_a_moment_is_retried_but_a_busy_lock_is_not() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir().unwrap();
        let store = TrustedStore::at(&root.path().join("private")).unwrap();
        store.write("record", b"old").unwrap();
        // As a scanner does: reading is shared, replacing is not.
        let reader = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(store.directory().join("record"))
            .unwrap();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                std::thread::sleep(std::time::Duration::from_millis(100));
                drop(reader);
            });
            store.write("record", b"new").unwrap();
        });
        assert_eq!(store.read("record").unwrap().unwrap(), b"new");

        let _held = store.lock("guard").unwrap();
        let start = std::time::Instant::now();
        assert!(store.lock("guard").unwrap_err().contains("busy"));
        assert!(start.elapsed() < std::time::Duration::from_millis(250));
    }

    #[test]
    fn stable_lock_and_validated_replacement() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path().join("Tools");
        let store = TrustedStore::at(&dir).unwrap();
        let other = TrustedStore::at(&dir).unwrap();
        let guard = store.lock("collections.lock").unwrap();
        assert!(other.lock("collections.lock").is_err());
        assert!(fs::rename(&dir, root.path().join("swap")).is_err());
        drop(guard);
        let empty = other.collections(None).unwrap();
        let edit = empty.edit(Action::Save(
            "Work".into(),
            vec![Item {
                path: r"C:\file".into(),
                stamp: None,
            }],
        ));
        let saved = store.collections(Some(edit)).unwrap();
        let stale = saved.edit(Action::Rename(1, "Archive".into()));
        let clear = other.collections(Some(saved.edit(Action::Clear))).unwrap();
        assert!(store.collections(Some(stale)).is_err());
        assert_eq!(store.collections(None).unwrap(), clear);
        let data = dir.join("collections");
        let bytes = fs::read(&data).unwrap();
        fs::hard_link(&data, dir.join("alias")).unwrap();
        assert!(store.read("collections").is_err());
        assert!(store.write("collections", b"overwrite").is_err());
        assert_eq!(fs::read(&data).unwrap(), bytes);
        fs::hard_link(dir.join("collections.lock"), dir.join("lock-alias")).unwrap();
        assert!(store.lock("collections.lock").is_err());
    }

    #[test]
    fn untrusted_directory_or_data_never_receives_private_records() {
        let root = tempfile::tempdir().unwrap();
        assert!(TrustedStore::at(root.path()).is_err());
        let dir = root.path().join("Tools");
        let store = TrustedStore::at(&dir).unwrap();
        fs::write(dir.join("untrusted"), b"preserve").unwrap();
        assert!(store.write("untrusted", b"no").is_err());
        assert_eq!(fs::read(dir.join("untrusted")).unwrap(), b"preserve");
        assert!(store.write(r"..\elsewhere", b"no").is_err());
    }
}
