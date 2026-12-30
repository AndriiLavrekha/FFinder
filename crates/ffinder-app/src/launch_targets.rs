//! Trusted launch destinations, lazy Start menu enumeration, closed
//! `ms-settings:` table, and safe file-activation classifier (ADR 0017).
//!
//! Typed input is always data — never a command line or URI. Executables,
//! scripts, shortcuts, unknown extensions, and disguised `MZ`-header files
//! default to **Reveal** instead of launching.

use crate::extract::{MAX_LNK_BYTES, parse_lnk_for_launch};
use crate::file_actions::checked;
use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::GENERIC_READ;

pub const MAX_START_MENU_ENTRIES: usize = 500;
pub const MAX_START_MENU_DEPTH: usize = 8;

/// Closed internal table of permitted Windows Settings pages (zero user URIs).
pub const APPROVED_SETTINGS: &[(&str, &str)] = &[
    ("Display settings", "ms-settings:display"),
    ("Storage settings", "ms-settings:storagesense"),
    ("Installed apps", "ms-settings:appsfeatures"),
    ("Windows Update", "ms-settings:windowsupdate"),
    ("Privacy & security", "ms-settings:privacy"),
];

const BLOCKED_INTERPRETERS: &[&str] = &[
    "cmd.exe",
    "powershell.exe",
    "powershell_ise.exe",
    "pwsh.exe",
    "wscript.exe",
    "cscript.exe",
    "mshta.exe",
    "rundll32.exe",
    "regsvr32.exe",
];

const UNSAFE_LAUNCH_EXTS: &[&str] = &[
    "exe", "dll", "com", "scr", "bat", "cmd", "ps1", "psm1", "vbs", "vbe", "js", "jse", "wsf",
    "wsh", "hta", "msc", "msi", "msix", "appx", "lnk", "url", "pif", "reg", "jar", "py", "sh",
];

const SAFE_DOC_EXTS: &[&str] = &[
    "txt", "md", "pdf", "png", "jpg", "jpeg", "webp", "bmp", "gif", "docx", "xlsx", "pptx", "odt",
    "ods", "odp", "csv", "json", "toml", "yaml", "yml", "xml", "log",
];

/// Verified zero-argument Start menu application target.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TrustedAppTarget {
    pub display_name: String,
    pub shortcut_path: String,
    pub target_exe: String,
}

/// Safe default action for activating a search/launcher file result.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FileActivationPolicy {
    /// Only verified non-executable eligible documents and folders may open.
    OpenAllowed,
    /// Reveal in folder for executables, scripts, shortcuts, unknown, or MZ files.
    RevealOnly,
}

fn trusted_install_roots() -> Vec<String> {
    let mut roots = Vec::new();
    for (var, suffix) in [
        ("ProgramFiles", ""),
        ("ProgramFiles(x86)", ""),
        ("SystemRoot", r"\System32"),
    ] {
        if let Some(val) = std::env::var_os(var)
            && let Some(s) = val.to_str()
        {
            let trimmed = s.trim().trim_end_matches('\\');
            let candidate = format!("{trimmed}{suffix}\\");
            if is_clean_local_abs_path(&candidate) {
                roots.push(ffinder_gui::fold_name(&candidate));
            }
        }
    }
    roots
}

fn is_clean_local_abs_path(target: &str) -> bool {
    if target.starts_with(r"\\")
        || target.contains([
            '"', '\'', '\0', '\r', '\n', '/', '&', '|', ';', '`', '$', '<', '>', '!', '%', '^',
        ])
    {
        return false;
    }
    let bytes = target.as_bytes();
    if bytes.len() < 4
        || !bytes[0].is_ascii_alphabetic()
        || bytes[1] != b':'
        || bytes[2] != b'\\'
        || target[2..].contains(':')
    {
        return false;
    }
    !Path::new(target).components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir | std::path::Component::CurDir
        )
    })
}

fn explorer_path_from_system_root(
    system_root: Option<std::ffi::OsString>,
) -> Result<PathBuf, String> {
    let root = system_root
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| "Windows directory is unavailable.".to_owned())?;
    let root_str = root.to_str().ok_or("Windows directory path is invalid.")?;
    if !is_clean_local_abs_path(root_str) {
        return Err("Windows directory path is unsafe.".into());
    }
    Ok(root.join("explorer.exe"))
}

/// Returns `true` only when `target` is a plain `.exe` inside a trusted,
/// non-user-writable Windows install root and is not a command interpreter.
pub fn is_trusted_exe_target(target: &str) -> bool {
    if !is_clean_local_abs_path(target) {
        return false;
    }
    let p = Path::new(target);
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
        return false;
    }
    let Some(leaf) = p.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if BLOCKED_INTERPRETERS.contains(&leaf.to_ascii_lowercase().as_str()) {
        return false;
    }
    let folded = ffinder_gui::fold_name(target);
    let roots = trusted_install_roots();
    roots.iter().any(|root| folded.starts_with(root))
}

/// Classifies a file for default launcher activation. Reads the first 2 bytes
/// to catch disguised/renamed PE (`MZ`) executables regardless of extension.
pub fn classify_file_activation(path: &Path) -> FileActivationPolicy {
    let Ok(mut item) = checked::item(path, GENERIC_READ, false) else {
        return FileActivationPolicy::RevealOnly;
    };
    if item.stamp.directory {
        return FileActivationPolicy::OpenAllowed;
    }
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_default();
    if UNSAFE_LAUNCH_EXTS.contains(&ext.as_str()) || !SAFE_DOC_EXTS.contains(&ext.as_str()) {
        return FileActivationPolicy::RevealOnly;
    }
    // Sniff first 2 bytes to catch renamed executables or scripts disguised as docs.
    let mut magic = [0u8; 2];
    if let Ok(n) = item.file.read(&mut magic)
        && n >= 2
        && magic == *b"MZ"
    {
        return FileActivationPolicy::RevealOnly;
    }
    FileActivationPolicy::OpenAllowed
}

/// Lazily walks user + common Start menu roots under A2 checks and passive
/// `.lnk` parsing, returning only zero-argument trusted `.exe` targets.
pub fn enumerate_trusted_start_menu_apps() -> Vec<TrustedAppTarget> {
    let mut roots = Vec::<PathBuf>::new();
    if let Some(roaming) = dirs::data_dir() {
        roots.push(roaming.join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    if let Ok(pd) = std::env::var("ProgramData") {
        roots.push(PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs"));
    }
    let mut out = Vec::new();
    let per_root_cap = (MAX_START_MENU_ENTRIES / roots.len().max(1)).max(1);
    for root in roots {
        let Ok(root_meta) = std::fs::symlink_metadata(&root) else {
            continue;
        };
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            if root_meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
                || !root_meta.is_dir()
            {
                continue;
            }
        }
        let mut visited = 0usize;
        let mut queue = VecDeque::from([(root, 0usize)]);
        while let Some((dir, depth)) = queue.pop_front() {
            if depth > MAX_START_MENU_DEPTH || visited >= per_root_cap {
                break;
            }
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                visited += 1;
                if visited > per_root_cap {
                    break;
                }
                let p = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&p) else {
                    continue;
                };
                {
                    use std::os::windows::fs::MetadataExt;
                    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
                        continue;
                    }
                }
                if meta.is_dir() {
                    queue.push_back((p, depth + 1));
                    continue;
                }
                if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                    continue;
                }
                if let Ok((target, _pinned)) = inspect_launch_shortcut(&p) {
                    let name = p
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("App")
                        .to_owned();
                    out.push(TrustedAppTarget {
                        display_name: name,
                        shortcut_path: p.to_string_lossy().into_owned(),
                        target_exe: target,
                    });
                }
            }
        }
    }
    out.sort_by(|a, b| {
        a.display_name
            .to_lowercase()
            .cmp(&b.display_name.to_lowercase())
    });
    out
}

fn inspect_launch_shortcut(lnk_path: &Path) -> Result<(String, std::fs::File), &'static str> {
    let mut item = checked::item(lnk_path, GENERIC_READ, false)
        .map_err(|_| "Shortcut could not be opened safely.")?;
    if item.stamp.directory || item.stamp.size > MAX_LNK_BYTES as u64 {
        return Err("Shortcut is not a supported local file.");
    }
    let mut bytes = Vec::new();
    (&mut item.file)
        .take(MAX_LNK_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "Could not read shortcut bytes.")?;
    let target = parse_lnk_for_launch(&bytes)?;
    if !is_trusted_exe_target(&target) {
        return Err("Target executable is outside trusted install folders.");
    }
    // Hold target open with FILE_SHARE_READ through launch so it cannot be replaced.
    let target_item = checked::item(Path::new(&target), GENERIC_READ, false)
        .map_err(|_| "Target executable is missing or unsafe.")?;
    if target_item.stamp.directory {
        return Err("Target is not a regular executable.");
    }
    Ok((target, target_item.file))
}

/// Revalidates both shortcut and target `.exe` immediately before launching
/// the exact `.exe` directly with zero arguments (never executes the `.lnk`).
pub fn launch_trusted_app(shortcut_path: &str, expected_exe: &str) -> Result<(), String> {
    let (current_target, _pinned_exe) = inspect_launch_shortcut(Path::new(shortcut_path))?;
    if ffinder_gui::fold_name(&current_target) != ffinder_gui::fold_name(expected_exe) {
        return Err("Application shortcut target changed since review.".into());
    }
    let mut cmd = std::process::Command::new(&current_target);
    if let Ok(cwd) = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or(())
        .map(|r| r.join("System32"))
    {
        cmd.current_dir(cwd);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|_| "Could not launch the approved application.".to_owned())
}

/// Opens ONLY entries present in the closed internal `APPROVED_SETTINGS` table,
/// invoking `%SystemRoot%\explorer.exe` by absolute path (never bare name).
pub fn open_approved_setting(uri: &str) -> Result<(), String> {
    if !APPROVED_SETTINGS.iter().any(|(_, allowed)| *allowed == uri) {
        return Err("Requested settings page is not in the approved list.".into());
    }
    let explorer = explorer_path_from_system_root(std::env::var_os("SystemRoot"))?;
    std::process::Command::new(explorer)
        .arg(uri)
        .spawn()
        .map(|_| ())
        .map_err(|_| "Could not open Windows Settings.".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_lnk(target: &str, extra_flags: u32) -> Vec<u8> {
        let clsid: [u8; 16] = [
            0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x46,
        ];
        let mut out = Vec::new();
        out.extend_from_slice(&0x4Cu32.to_le_bytes());
        out.extend_from_slice(&clsid);
        out.extend_from_slice(&(0x02u32 | extra_flags).to_le_bytes());
        out.resize(76, 0);
        let mut info = Vec::new();
        let hdr_size = 0x24u32;
        info.resize(hdr_size as usize, 0);
        info[4..8].copy_from_slice(&hdr_size.to_le_bytes());
        info[8..12].copy_from_slice(&0x01u32.to_le_bytes());
        let base_off = info.len() as u32;
        for u in target.encode_utf16() {
            info.extend_from_slice(&u.to_le_bytes());
        }
        info.extend_from_slice(&0u16.to_le_bytes());
        let suf_off = info.len() as u32;
        info.extend_from_slice(&0u16.to_le_bytes());
        info[28..32].copy_from_slice(&base_off.to_le_bytes());
        info[32..36].copy_from_slice(&suf_off.to_le_bytes());
        let total = info.len() as u32;
        info[0..4].copy_from_slice(&total.to_le_bytes());
        out.extend_from_slice(&info);
        out
    }

    #[test]
    fn typed_input_is_data() {
        // Metacharacters, remote targets, user-writable dirs, and interpreters are rejected.
        for bad in [
            r"C:\Windows\System32\cmd.exe",
            r"C:\Windows\System32\powershell.exe",
            r"C:\Users\Demo\AppData\Local\evil.exe",
            r"\\server\share\app.exe",
            r"C:\Program Files\App\tool.bat",
            r"C:\Program Files\App\app.exe & calc.exe",
            r"C:\Program Files\..\Users\Demo\evil.exe",
            r"C:\Program Files\App\note.txt:payload.exe",
        ] {
            assert!(!is_trusted_exe_target(bad), "should reject {bad}");
        }
        assert!(is_trusted_exe_target(r"C:\Program Files\Demo\demo.exe"));
        assert!(is_trusted_exe_target(r"C:\Windows\System32\notepad.exe"));

        // Shortcuts with arguments (0x20) or RunAsUser (0x2000) are rejected.
        let clean = build_lnk(r"C:\Program Files\Demo\demo.exe", 0);
        assert!(parse_lnk_for_launch(&clean).is_ok());
        assert!(parse_lnk_for_launch(&build_lnk(r"C:\Program Files\Demo\demo.exe", 0x20)).is_err());
        assert!(
            parse_lnk_for_launch(&build_lnk(r"C:\Program Files\Demo\demo.exe", 0x2000)).is_err()
        );

        // Renamed executable disguised as .txt or .pdf defaults to RevealOnly!
        let dir = tempfile::tempdir().unwrap();
        let fake_pdf = dir.path().join("invoice.pdf");
        std::fs::write(&fake_pdf, b"MZ\x90\x00disguised").unwrap();
        assert_eq!(
            classify_file_activation(&fake_pdf),
            FileActivationPolicy::RevealOnly
        );
        let fake_doc = dir.path().join("script.lnk");
        std::fs::write(&fake_doc, &clean).unwrap();
        assert_eq!(
            classify_file_activation(&fake_doc),
            FileActivationPolicy::RevealOnly
        );
        let real_txt = dir.path().join("notes.txt");
        std::fs::write(&real_txt, b"plain hello").unwrap();
        assert_eq!(
            classify_file_activation(&real_txt),
            FileActivationPolicy::OpenAllowed
        );

        // Non-approved settings URIs fail closed; bare explorer.exe is never used.
        assert!(open_approved_setting("ms-settings:evil;calc").is_err());
        assert!(open_approved_setting("https://example.com").is_err());
        assert!(explorer_path_from_system_root(None).is_err());
        assert!(explorer_path_from_system_root(Some("relative\\Windows".into())).is_err());
        assert!(explorer_path_from_system_root(Some(r"\\server\share".into())).is_err());
        for flag in [0x100u32, 0x200, 0x1000, 0x0200_0000] {
            assert!(
                parse_lnk_for_launch(&build_lnk(r"C:\Program Files\Demo\demo.exe", flag)).is_err(),
                "should reject flag {flag:#x}"
            );
        }
    }
}
