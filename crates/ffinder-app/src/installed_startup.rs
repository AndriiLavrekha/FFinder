//! Windows Installer owns the optional sign-in feature for the installed
//! executable. A portable copy must never change that feature or vice versa.
use crate::startup_registry::{RUN_KEY, registry_string, set_string};
use ffinder_gui::StartupMode;
use std::path::Path;
use windows_sys::Win32::Foundation::ERROR_SUCCESS;
use windows_sys::Win32::System::ApplicationInstallationAndServicing::{
    INSTALLSTATE_ABSENT, INSTALLSTATE_LOCAL, MsiConfigureFeatureW, MsiGetProductCodeW,
    MsiQueryFeatureStateW,
};
use windows_sys::core::w;

// Windows Installer owns the entire Run command, including repair and upgrade.
// Only the choice of window visibility belongs to the application.
const SETTINGS: &str = r"Software\FFinder";
const SHOW_WINDOW: &str = "ShowWindowAtSignIn";

pub(super) fn show_window() -> Result<bool, String> {
    let value = registry_string(SETTINGS, SHOW_WINDOW).map_err(|error| error.to_string())?;
    Ok(value.as_deref() == Some("1"))
}

fn owns_executable(marker: &str, executable: &Path) -> bool {
    Path::new(marker).is_absolute()
        && executable
            .as_os_str()
            .eq_ignore_ascii_case(Path::new(marker).as_os_str())
}

// The per-user MSI reserves this location. A missing marker there is
// ambiguous and must never authorize changing the portable Run value.
fn installed_copy(executable: &Path, local: &Path, marker: Option<&str>) -> Result<bool, String> {
    let expected = local.join(r"Programs\FFinder\bin\ffinder.exe");
    // Resolve only the executable and the known local path. Do not follow
    // arbitrary paths from the registry, which might point to a network share.
    let in_install_dir = if executable
        .as_os_str()
        .eq_ignore_ascii_case(expected.as_os_str())
    {
        true
    } else {
        match expected.canonicalize() {
            Ok(reserved) => {
                let current = executable
                    .canonicalize()
                    .map_err(|e| format!("Cannot resolve running application: {e}"))?;
                reserved
                    .as_os_str()
                    .eq_ignore_ascii_case(current.as_os_str())
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
            Err(error) => return Err(format!("Cannot verify the installation path: {error}")),
        }
    };
    let registered = marker.is_some_and(|path| {
        owns_executable(path, executable) || (in_install_dir && owns_executable(path, &expected))
    });
    if in_install_dir != registered {
        return Err("Inconsistent installation path. Repair the installation or move the portable copy outside the reserved FFinder install directory.".into());
    }
    Ok(registered)
}

pub(super) fn is_installed(executable: &Path) -> Result<bool, String> {
    let marker = registry_string("Software\\FFinder\\Installer", "Application")
        .map_err(|error| error.to_string())?;
    let local =
        dirs::data_local_dir().ok_or("Cannot verify the per-user installation directory")?;
    installed_copy(executable, &local, marker.as_deref())
}

/// The program Windows Installer registered at its fixed location.
pub(super) fn installed_executable() -> Result<std::path::PathBuf, String> {
    let executable = dirs::data_local_dir()
        .ok_or("Cannot verify the per-user installation directory")?
        .join(r"Programs\FFinder\bin\ffinder.exe");
    if is_installed(&executable)? {
        Ok(executable)
    } else {
        Err("FFinder is not installed for this user.".into())
    }
}

pub(super) fn configure(
    executable: &Path,
    desired: Option<StartupMode>,
) -> Result<Option<StartupMode>, String> {
    let installed = registry_string("Software\\FFinder\\Installer", "Application")
        .map_err(|error| error.to_string())?;
    let local =
        dirs::data_local_dir().ok_or("Cannot verify the per-user installation directory")?;
    if !installed_copy(executable, &local, installed.as_deref())? {
        return Ok(None);
    }
    let registered = installed
        .as_deref()
        .ok_or("Missing installer registration")?;
    let verify = |enabled| {
        let command =
            registry_string(RUN_KEY, "FFinderInstalledTray").map_err(|error| error.to_string())?;
        verify_registration(Path::new(registered), enabled, command.as_deref())
    };
    let enabled = configure_feature(
        Feature::Login,
        desired.map(|m| m != StartupMode::Off),
        verify,
        || {
            if let Some(mode) = desired
                && mode != StartupMode::Off
            {
                let show = mode == StartupMode::Window;
                if show_window()? != show {
                    set_string(SETTINGS, SHOW_WINDOW, if show { "1" } else { "0" })
                        .map_err(|error| error.to_string())?;
                }
            }
            Ok(())
        },
    )?;
    let mode = if !enabled {
        StartupMode::Off
    } else if show_window()? {
        StartupMode::Window
    } else {
        StartupMode::Background
    };
    Ok(Some(mode))
}

enum Feature {
    Login,
    Explorer,
}

fn configure_feature(
    option: Feature,
    desired: Option<bool>,
    verify: impl Fn(bool) -> Result<(), String>,
    prepare: impl FnOnce() -> Result<(), String>,
) -> Result<bool, String> {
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
    let feature = match option {
        Feature::Login => w!("LoginStartup"),
        Feature::Explorer => w!("ExplorerSearch"),
    };
    // SAFETY: successful product lookup and w! supply terminated strings.
    let state = || match unsafe { MsiQueryFeatureStateW(product.as_ptr(), feature) } {
        INSTALLSTATE_LOCAL => Ok(true),
        INSTALLSTATE_ABSENT => Ok(false),
        code => Err(format!(
            "Cannot read the installer feature (MSI state {code})"
        )),
    };
    let current = state()?;
    verify(current)?;
    let enabled = desired.unwrap_or(current);
    prepare()?;
    if current != enabled {
        let target = if enabled {
            INSTALLSTATE_LOCAL
        } else {
            INSTALLSTATE_ABSENT
        };
        // SAFETY: both pointers are valid through the call and target is a supported state.
        let result = unsafe { MsiConfigureFeatureW(product.as_ptr(), feature, target) };
        if result != ERROR_SUCCESS {
            return Err(format!(
                "Cannot update the installer feature (MSI error {result})"
            ));
        }
        if state()? != enabled {
            return Err("Windows Installer did not apply the feature change".into());
        }
        verify(enabled)?;
    }
    Ok(enabled)
}

const INSTALLED_VERB: &str = r"Software\Classes\Directory\shell\FFinderInstalled";
const PORTABLE_VERB: &str = r"Software\Classes\Directory\shell\FFinderPortable";
const VERB_LABEL: &str = "Search with FFinder";

fn explorer_command(exe: &Path) -> Result<String, String> {
    let path = exe.to_str().ok_or("Invalid executable path")?;
    Ok(format!(r#""{path}" search-here "%1""#))
}

pub(super) fn configure_explorer(desired: Option<bool>) -> Result<bool, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let installed = is_installed(&exe)?;
    let key = if installed {
        INSTALLED_VERB
    } else {
        PORTABLE_VERB
    };
    let command_key = format!(r"{key}\command");
    let expected = explorer_command(&exe)?;
    let state = || {
        let command = registry_string(&command_key, "").map_err(|e| e.to_string())?;
        let label = registry_string(key, "").map_err(|e| e.to_string())?;
        match (command, label) {
            (None, None) => Ok(false),
            (Some(value), Some(label))
                if value.eq_ignore_ascii_case(&expected) && label == VERB_LABEL =>
            {
                Ok(true)
            }
            _ => Err(if installed {
                "Repair the FFinder installation to restore the Explorer command."
            } else {
                "Another portable copy owns the Explorer command. Disable it there first."
            }
            .to_owned()),
        }
    };
    if installed {
        return configure_feature(
            Feature::Explorer,
            desired,
            |enabled| {
                if state()? != enabled {
                    return Err(
                        "File Explorer registration is inconsistent. Repair the installation."
                            .into(),
                    );
                }
                Ok(())
            },
            || Ok(()),
        );
    }
    let current = state()?;
    if let Some(enabled) = desired
        && current != enabled
    {
        if enabled {
            set_string(key, "", VERB_LABEL).map_err(|e| e.to_string())?;
            if let Err(error) = set_string(&command_key, "", &expected) {
                let _ = remove_key(key);
                return Err(error.to_string());
            }
        } else {
            remove_key(&command_key)?;
            remove_key(key)?;
        }
        return state();
    }
    Ok(current)
}

fn remove_key(path: &str) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyW};
    let name = crate::startup_registry::wide_null(path);
    // SAFETY: name is a terminated local subkey. Only the two known portable
    // verb keys are used, after verifying that the running executable owns them.
    let result = unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, name.as_ptr()) };
    if result != ERROR_SUCCESS {
        return Err(format!(
            "Cannot remove Explorer command (Windows error {result})"
        ));
    }
    Ok(())
}

fn verify_registration(
    executable: &Path,
    enabled: bool,
    command: Option<&str>,
) -> Result<(), String> {
    let expected = format!("\"{}\" tray --login", executable.display());
    match (enabled, command) {
        (false, None) => Ok(()),
        (true, Some(value)) if value.eq_ignore_ascii_case(&expected) => Ok(()),
        _ => Err("The installed sign-in command and Windows Installer feature disagree. Repair the installation and check startup again.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explorer_passes_exactly_one_quoted_folder() {
        let path = Path::new(r"C:\My apps\ffinder.exe");
        assert_eq!(
            explorer_command(path).unwrap(),
            r#""C:\My apps\ffinder.exe" search-here "%1""#
        );
    }
    #[test]
    fn installed_startup_checks_the_actual_quoted_command() {
        let path = Path::new(r"C:\Program Files\FFinder\ffinder.exe");
        let command = r#""C:\Program Files\FFinder\ffinder.exe" tray --login"#;
        assert!(verify_registration(path, true, Some(command)).is_ok());
        assert!(verify_registration(path, false, None).is_ok());
        assert!(verify_registration(path, true, None).is_err());
        assert!(verify_registration(path, false, Some(command)).is_err());
        assert!(
            verify_registration(
                path,
                true,
                Some(r#""C:\portable\ffinder.exe" tray --login"#)
            )
            .is_err()
        );
        assert!(
            verify_registration(
                path,
                true,
                Some(r"C:\Program Files\FFinder\ffinder.exe tray --login")
            )
            .is_err()
        );
    }
    #[test]
    fn damaged_install_marker_cannot_redirect_changes_to_portable_startup() {
        let local = Path::new(r"C:\Users\Example\AppData\Local");
        let installed = local.join(r"Programs\FFinder\bin\ffinder.exe");
        let portable = Path::new(r"D:\portable\bin\ffinder.exe");
        assert!(installed_copy(&installed, local, None).is_err());
        assert!(installed_copy(&installed, local, portable.to_str()).is_err());
        assert!(installed_copy(portable, local, portable.to_str()).is_err());
        assert!(installed_copy(&installed, local, installed.to_str()).unwrap());
        assert!(!installed_copy(portable, local, installed.to_str()).unwrap());
        assert!(!installed_copy(portable, local, None).unwrap());
    }

    #[test]
    fn extended_windows_path_cannot_bypass_a_missing_marker() {
        let temp = tempfile::tempdir().unwrap();
        let executable = temp.path().join(r"Programs\FFinder\bin\ffinder.exe");
        std::fs::create_dir_all(executable.parent().unwrap()).unwrap();
        std::fs::write(&executable, b"fixture").unwrap();
        let alternate = executable.canonicalize().unwrap();
        assert!(installed_copy(&alternate, temp.path(), None).is_err());
        assert!(installed_copy(&alternate, temp.path(), executable.to_str()).unwrap());
        let portable = temp.path().join("portable.exe");
        std::fs::write(&portable, b"fixture").unwrap();
        assert!(!installed_copy(&portable, temp.path(), executable.to_str()).unwrap());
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
