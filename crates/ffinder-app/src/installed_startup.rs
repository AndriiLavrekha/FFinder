//! Windows Installer owns the optional sign-in feature for the installed
//! executable. A portable copy must never change that feature or vice versa.
use std::path::Path;
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_PATH_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLSTATE_ABSENT, INSTALLSTATE_LOCAL, MsiConfigureFeatureW, MsiGetProductCodeW,
    MsiQueryFeatureStateW,
};
use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows_sys::core::w;

fn registry_string(key: &str, name: &str) -> Result<Option<String>, String> {
    let key = crate::startup_registry::wide_null(key);
    let name = crate::startup_registry::wide_null(name);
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
            let path = buffer[..bytes as usize / 2]
                .strip_suffix(&[0])
                .ok_or("Malformed startup registry value")?;
            String::from_utf16(path)
                .map(Some)
                .map_err(|_| "Invalid startup registry value".into())
        }
        code => Err(format!(
            "Cannot read the startup registry (Windows error {code})"
        )),
    }
}

fn owns_executable(marker: &str, executable: &Path) -> bool {
    Path::new(marker).is_absolute()
        && executable
            .as_os_str()
            .eq_ignore_ascii_case(Path::new(marker).as_os_str())
}

pub(super) fn configure(executable: &Path, desired: Option<bool>) -> Result<Option<bool>, String> {
    let installed = registry_string("Software\\FFinder\\Installer", "Application")?;
    if !installed.is_some_and(|path| owns_executable(&path, executable)) {
        return Ok(None);
    }
    // Resolve the product from our fixed Application component, never from
    // a product code supplied by the caller or a registry string.
    let mut product = [0u16; 39];
    // SAFETY: the component GUID is terminated and MSI requires a 39-WCHAR buffer.
    let result = unsafe {
        MsiGetProductCodeW(
            w!("{EB7BC762-6C12-4B50-8FB0-C305C0C2D081}"),
            product.as_mut_ptr(),
        )
    };
    if result != ERROR_SUCCESS {
        return Err(format!(
            "Cannot identify the installed FFinder package (MSI error {result})"
        ));
    }
    let feature = w!("LoginStartup");
    // SAFETY: successful product lookup and w! supply terminated strings.
    let state = || match unsafe { MsiQueryFeatureStateW(product.as_ptr(), feature) } {
        INSTALLSTATE_LOCAL => Ok(true),
        INSTALLSTATE_ABSENT => Ok(false),
        code => Err(format!(
            "Cannot read the installed startup feature (MSI state {code})"
        )),
    };
    let current = state()?;
    if let Some(enabled) = desired
        && current != enabled
    {
        let target = if enabled {
            INSTALLSTATE_LOCAL
        } else {
            INSTALLSTATE_ABSENT
        };
        // SAFETY: both pointers are valid through the call and target is a supported state.
        let result = unsafe { MsiConfigureFeatureW(product.as_ptr(), feature, target) };
        if result != ERROR_SUCCESS {
            return Err(format!(
                "Cannot update the installed startup feature (MSI error {result})"
            ));
        }
        if state()? != enabled {
            return Err("Windows Installer did not apply the startup change".into());
        }
    }

    let enabled = desired.unwrap_or(current);
    let command = registry_string(
        r"Software\Microsoft\Windows\CurrentVersion\Run",
        "FFinderInstalledTray",
    )?;
    verify_registration(executable, enabled, command.as_deref())?;
    Ok(Some(enabled))
}

fn verify_registration(
    executable: &Path,
    enabled: bool,
    command: Option<&str>,
) -> Result<(), String> {
    match (enabled,command){
        (false,None)=>Ok(()),
        (true,Some(value)) if value.eq_ignore_ascii_case(&format!("\"{}\" tray",executable.display()))=> Ok(()),
        _=>Err("The installed sign-in command and Windows Installer feature disagree. Repair the installation and check startup again.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installed_startup_checks_the_actual_quoted_command() {
        let path = Path::new(r"C:\Program Files\FFinder\ffinder.exe");
        let command = r#""C:\Program Files\FFinder\ffinder.exe" tray"#;
        assert!(verify_registration(path, true, Some(command)).is_ok());
        assert!(verify_registration(path, false, None).is_ok());
        assert!(verify_registration(path, true, None).is_err());
        assert!(verify_registration(path, false, Some(command)).is_err());
        assert!(
            verify_registration(path, true, Some(r#""C:\portable\ffinder.exe" tray"#)).is_err()
        );
        assert!(
            verify_registration(
                path,
                true,
                Some(r"C:\Program Files\FFinder\ffinder.exe tray")
            )
            .is_err()
        );
    }
    #[test]
    fn only_the_registered_executable_uses_the_installer_feature() {
        let marker = r"C:\Users\Example\Programs\FFinder\bin\ffinder.exe";
        assert!(owns_executable(marker, Path::new(&marker.to_uppercase())));
        assert!(!owns_executable(
            marker,
            Path::new(r"C:\portable\bin\ffinder.exe")
        ));
        assert!(!owns_executable("ffinder.exe", Path::new("ffinder.exe")));
    }
}
