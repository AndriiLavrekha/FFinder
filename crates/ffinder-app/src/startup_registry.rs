//! Current-user Windows startup registration. The portable copy owns one
//! Run value. The installed copy leaves its separate value to Windows Installer.

#[cfg(windows)]
use ffinder_gui::StartupMode;
use std::fmt;
#[cfg(windows)]
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_INVALID_DATA, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS},
    System::Registry::{
        HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
    },
};

#[cfg(windows)]
pub(super) const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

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
    pub(super) fn configure(
        &self,
        executable: &str,
        desired: Option<StartupMode>,
    ) -> Result<StartupMode, String> {
        let window = format!("\"{executable}\"");
        let background = format!("{window} tray");
        match desired {
            Some(StartupMode::Window) => set_string(RUN_KEY, &self.value_name, &window),
            Some(StartupMode::Background) => self.enable(executable),
            Some(StartupMode::Off) => self.disable(),
            None => Ok(()),
        }
        .map_err(|error| error.to_string())?;
        let command =
            registry_string(RUN_KEY, &self.value_name).map_err(|error| error.to_string())?;
        match command {
            None => Ok(StartupMode::Off),
            Some(value) if value.eq_ignore_ascii_case(&window) => Ok(StartupMode::Window),
            Some(value) if value.eq_ignore_ascii_case(&background) => Ok(StartupMode::Background),
            Some(_) => Err(
                "A different portable copy is set to start. Turn off startup in that copy first."
                    .into(),
            ),
        }
    }

    /// Register the quiet tray launch used by the command line.
    pub fn enable(&self, executable: &str) -> Result<(), StartupRegistryError> {
        set_string(RUN_KEY, &self.value_name, &format!("\"{executable}\" tray"))
    }

    /// Remove only this value. A missing registration is already disabled.
    pub fn disable(&self) -> Result<(), StartupRegistryError> {
        let key = wide_null(RUN_KEY);
        let name = wide_null(&self.value_name);
        // SAFETY: both UTF-16 strings are terminated and live through the call.
        match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) } {
            ERROR_SUCCESS | ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(()),
            code => Err(StartupRegistryError {
                operation: "RegDeleteKeyValueW",
                code,
            }),
        }
    }

    pub fn status(&self) -> Result<bool, StartupRegistryError> {
        Ok(registry_string(RUN_KEY, &self.value_name)?.is_some())
    }
}

#[cfg(windows)]
pub(super) fn registry_string(
    key: &str,
    name: &str,
) -> Result<Option<String>, StartupRegistryError> {
    let key = wide_null(key);
    let name = wide_null(name);
    let mut buffer = vec![0u16; 32768];
    let mut bytes = (buffer.len() * 2) as u32;
    // SAFETY: the subkey and name are terminated, and bytes describes the
    // writable UTF-16 buffer. RegGetValue checks the registry value type.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match result {
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Ok(None),
        ERROR_SUCCESS => {
            let invalid = StartupRegistryError {
                operation: "Read startup setting",
                code: ERROR_INVALID_DATA,
            };
            let value = buffer[..bytes as usize / 2]
                .strip_suffix(&[0])
                .ok_or_else(|| invalid.clone())?;
            String::from_utf16(value).map(Some).map_err(|_| invalid)
        }
        code => Err(StartupRegistryError {
            operation: "RegGetValueW",
            code,
        }),
    }
}

#[cfg(windows)]
pub(super) fn set_string(key: &str, name: &str, value: &str) -> Result<(), StartupRegistryError> {
    let key = wide_null(key);
    let name = wide_null(name);
    let data = wide_null(value);
    // SAFETY: the strings live through the call and the byte count includes
    // the terminating UTF-16 NUL. No owned key handles are returned.
    let code = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            REG_SZ,
            data.as_ptr().cast(),
            (data.len() * 2) as u32,
        )
    };
    match code {
        ERROR_SUCCESS => Ok(()),
        code => Err(StartupRegistryError {
            operation: "RegSetKeyValueW",
            code,
        }),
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
pub(super) fn wide_null(value: &str) -> Vec<u16> {
    value.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn portable_sign_in_opens_the_window_or_starts_quietly() {
        struct Cleanup<'a>(&'a StartupRegistry);
        impl Drop for Cleanup<'_> {
            fn drop(&mut self) {
                let _ = self.0.disable();
            }
        }
        let registry =
            StartupRegistry::for_value_name(&format!("FFinderWindowTest{}", std::process::id()));
        let _cleanup = Cleanup(&registry);
        let path = r"C:\Example Files\ffinder.exe";
        for (mode, expected) in [
            (
                StartupMode::Window,
                Some(r#""C:\Example Files\ffinder.exe""#),
            ),
            (
                StartupMode::Background,
                Some(r#""C:\Example Files\ffinder.exe" tray"#),
            ),
            (StartupMode::Off, None),
        ] {
            assert_eq!(registry.configure(path, Some(mode)).unwrap(), mode);
            if expected.is_some() {
                assert!(registry.configure(r"D:\other\ffinder.exe", None).is_err());
            }
            assert_eq!(registry.configure(path, None).unwrap(), mode);
            let actual = registry_string(RUN_KEY, &registry.value_name).unwrap();
            assert_eq!(actual.as_deref(), expected);
        }
    }
}
