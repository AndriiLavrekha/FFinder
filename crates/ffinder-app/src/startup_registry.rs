//! Per-user login startup registration for the tray role through the HKCU
//! Run key (`Software\Microsoft\Windows\CurrentVersion\Run`).
//!
//! No elevation is required: the key lives in the current user's hive.
//! Win32 unsafe boundary (documented APIs only): RegOpenKeyExW,
//! RegSetValueExW, RegQueryValueExW, RegDeleteValueW, RegCloseKey.

use std::fmt;

/// Production Run-key value name for the tray role.
pub const STARTUP_RUN_VALUE_NAME: &str = "FFinderTray";

/// Win32 failure while reading or writing the Run key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupRegistryError {
    operation: &'static str,
    code: u32,
}

impl fmt::Display for StartupRegistryError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} failed with Win32 error {}",
            self.operation, self.code
        )
    }
}

impl std::error::Error for StartupRegistryError {}

/// HKCU Run-key accessor for one value name. The value name is injectable so
/// tests can round-trip a scratch value in the real per-user hive without
/// touching the production registration.
pub struct StartupRegistry {
    value_name: String,
}

impl StartupRegistry {
    #[must_use]
    pub fn for_value_name(value_name: &str) -> Self {
        Self {
            value_name: value_name.to_owned(),
        }
    }

    /// Production registration for the tray role.
    #[must_use]
    pub fn for_tray() -> Self {
        Self::for_value_name(STARTUP_RUN_VALUE_NAME)
    }
}

#[cfg(windows)]
impl StartupRegistry {
    /// Registers `"<executable>" tray` to run at the current user's login.
    pub fn enable(&self, executable: &str) -> Result<(), StartupRegistryError> {
        let key = RunKey::open()?;
        let value_name = wide_null(&self.value_name);
        let command = format!("\"{executable}\" tray");
        let data: Vec<u16> = wide_null(&command);
        let byte_len = (data.len() * 2) as u32;
        // SAFETY: the key handle is open with write access; the value name
        // and REG_SZ data are NUL-terminated UTF-16 buffers living across
        // the call.
        let status = unsafe {
            registry_sys::RegSetValueExW(
                key.raw,
                value_name.as_ptr(),
                0,
                registry_sys::REG_SZ,
                data.as_ptr().cast(),
                byte_len,
            )
        };
        if status != registry_sys::ERROR_SUCCESS {
            return Err(StartupRegistryError {
                operation: "RegSetValueExW",
                code: status,
            });
        }
        Ok(())
    }

    /// Removes the registration; a missing value is not an error.
    pub fn disable(&self) -> Result<(), StartupRegistryError> {
        let key = RunKey::open()?;
        let value_name = wide_null(&self.value_name);
        // SAFETY: open key handle plus NUL-terminated value name.
        let status = unsafe { registry_sys::RegDeleteValueW(key.raw, value_name.as_ptr()) };
        if status != registry_sys::ERROR_SUCCESS && status != registry_sys::ERROR_FILE_NOT_FOUND {
            return Err(StartupRegistryError {
                operation: "RegDeleteValueW",
                code: status,
            });
        }
        Ok(())
    }

    /// Whether the registration currently exists.
    pub fn status(&self) -> Result<bool, StartupRegistryError> {
        let key = RunKey::open()?;
        let value_name = wide_null(&self.value_name);
        // SAFETY: open key handle plus NUL-terminated value name; null data
        // pointers query existence only.
        let status = unsafe {
            registry_sys::RegQueryValueExW(
                key.raw,
                value_name.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        match status {
            registry_sys::ERROR_SUCCESS => Ok(true),
            registry_sys::ERROR_FILE_NOT_FOUND => Ok(false),
            code => Err(StartupRegistryError {
                operation: "RegQueryValueExW",
                code,
            }),
        }
    }
}

#[cfg(not(windows))]
impl StartupRegistry {
    pub fn enable(&self, _executable: &str) -> Result<(), StartupRegistryError> {
        Err(StartupRegistryError {
            operation: "StartupRegistry::enable",
            code: 0,
        })
    }

    pub fn disable(&self) -> Result<(), StartupRegistryError> {
        Err(StartupRegistryError {
            operation: "StartupRegistry::disable",
            code: 0,
        })
    }

    pub fn status(&self) -> Result<bool, StartupRegistryError> {
        Err(StartupRegistryError {
            operation: "StartupRegistry::status",
            code: 0,
        })
    }
}

#[cfg(windows)]
struct RunKey {
    raw: *mut std::ffi::c_void,
}

#[cfg(windows)]
impl RunKey {
    fn open() -> Result<Self, StartupRegistryError> {
        let path = wide_null("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let mut raw = std::ptr::null_mut();
        // SAFETY: HKEY_CURRENT_USER is a predefined key; the subkey path is
        // NUL-terminated UTF-16; the opened key is closed by Drop. New Windows
        // accounts can lack the key, so it is created when missing.
        let status = unsafe {
            registry_sys::RegCreateKeyExW(
                registry_sys::HKEY_CURRENT_USER,
                path.as_ptr(),
                0,
                std::ptr::null(),
                0,
                registry_sys::KEY_QUERY_VALUE | registry_sys::KEY_SET_VALUE,
                std::ptr::null(),
                &mut raw,
                std::ptr::null_mut(),
            )
        };
        if status != registry_sys::ERROR_SUCCESS {
            return Err(StartupRegistryError {
                operation: "RegCreateKeyExW",
                code: status,
            });
        }
        Ok(Self { raw })
    }
}

#[cfg(windows)]
impl Drop for RunKey {
    fn drop(&mut self) {
        // SAFETY: the key handle is owned by this wrapper and closed once.
        unsafe {
            let _ = registry_sys::RegCloseKey(self.raw);
        }
    }
}

#[cfg(windows)]
pub(super) fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
mod registry_sys {
    use std::ffi::c_void;

    pub const HKEY_CURRENT_USER: *mut c_void = 0x8000_0001_u32 as usize as *mut c_void;
    pub const KEY_QUERY_VALUE: u32 = 0x0001;
    pub const KEY_SET_VALUE: u32 = 0x0002;
    pub const REG_SZ: u32 = 1;
    pub const ERROR_SUCCESS: u32 = 0;
    pub const ERROR_FILE_NOT_FOUND: u32 = 2;

    #[link(name = "advapi32")]
    unsafe extern "system" {
        pub fn RegCreateKeyExW(
            hKey: *mut c_void,
            lpSubKey: *const u16,
            Reserved: u32,
            lpClass: *const u16,
            dwOptions: u32,
            samDesired: u32,
            lpSecurityAttributes: *const c_void,
            phkResult: *mut *mut c_void,
            lpdwDisposition: *mut u32,
        ) -> u32;
        pub fn RegSetValueExW(
            hKey: *mut c_void,
            lpValueName: *const u16,
            Reserved: u32,
            dwType: u32,
            lpData: *const u8,
            cbData: u32,
        ) -> u32;
        pub fn RegQueryValueExW(
            hKey: *mut c_void,
            lpValueName: *const u16,
            lpReserved: *mut u32,
            lpType: *mut u32,
            lpData: *mut u8,
            lpcbData: *mut u32,
        ) -> u32;
        pub fn RegDeleteValueW(hKey: *mut c_void, lpValueName: *const u16) -> u32;
        pub fn RegCloseKey(hKey: *mut c_void) -> u32;
    }
}
