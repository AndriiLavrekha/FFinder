//! Passive Windows shortcut (`.lnk`) target inspection backed by the B3
//! Low-IL restricted worker (ADR 0016). Never invokes COM resolution, network
//! lookups, icon loading, or target execution.

use crate::extract::{LnkTarget, MAX_LNK_BYTES, parse_lnk_in_worker, parse_lnk_local_target};
use crate::file_actions::checked;
use ffinder_gui::{FileStamp, ShortcutStatus};
use std::io::Read;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use windows_sys::Win32::Foundation::GENERIC_READ;
use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;

const DRIVE_FIXED: u32 = 3;

/// Classifies a passively extracted local target path without following links
/// or triggering network/Explorer activity. Only a fixed local drive with no
/// reparse ancestor and a definitive `NotFound` yields `BrokenLocal`.
pub(crate) fn check_local_target(target: &str) -> ShortcutStatus {
    let path = Path::new(target);
    let b = target.as_bytes();
    if !b.first().is_some_and(u8::is_ascii_alphabetic)
        || b.get(1..3) != Some(b":\\")
        || target.starts_with(r"\\")
    {
        return ShortcutStatus::Unverifiable {
            reason: "Not a plain local drive path.".into(),
        };
    }
    let root_w: Vec<u16> = target[..3]
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: root_w is NUL-terminated. Only DRIVE_FIXED (3) is checked locally;
    // network, removable, optical, unmounted, and unknown drives stay Unverifiable.
    if unsafe { GetDriveTypeW(root_w.as_ptr()) } != DRIVE_FIXED {
        return ShortcutStatus::Unverifiable {
            reason: "Target is not on a fixed local drive.".into(),
        };
    }
    for ancestor in path.ancestors().skip(1) {
        if ancestor.as_os_str().len() <= 3 {
            break;
        }
        match std::fs::symlink_metadata(ancestor) {
            Ok(meta) => {
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    if meta.file_attributes()
                        & (0x400 | 0x1000 | 0x4_0000 | 0x40_0000 | 0x10_0000 | 0x40)
                        != 0
                    {
                        return ShortcutStatus::Unverifiable {
                            reason: "Target ancestor is a link, offline, or placeholder.".into(),
                        };
                    }
                }
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                return ShortcutStatus::Unverifiable {
                    reason: "Target ancestor could not be checked passively.".into(),
                };
            }
        }
    }
    match std::fs::symlink_metadata(path) {
        Ok(meta) => {
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                // Reparse points, offline files, and placeholders are not proved broken or valid.
                if meta.file_attributes()
                    & (0x400 | 0x1000 | 0x4_0000 | 0x40_0000 | 0x10_0000 | 0x40)
                    != 0
                {
                    return ShortcutStatus::Unverifiable {
                        reason: "Target is a link, offline file, or placeholder.".into(),
                    };
                }
            }
            let _ = meta;
            ShortcutStatus::ValidLocal {
                target: target.to_owned(),
            }
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => ShortcutStatus::BrokenLocal {
            target: target.to_owned(),
        },
        Err(_) => ShortcutStatus::Unverifiable {
            reason: "Target could not be checked passively.".into(),
        },
    }
}

/// Inspects a verified `.lnk` file through the restricted worker.
pub(crate) fn inspect_shortcut(
    path: &str,
    expected: Option<FileStamp>,
    cancel: &AtomicBool,
) -> Result<ShortcutStatus, String> {
    let path_ref = Path::new(path);
    let item = checked::item(path_ref, GENERIC_READ, false)
        .map_err(|_| "Could not access shortcut file safely.".to_owned())?;
    if item.stamp.directory {
        return Ok(ShortcutStatus::Unverifiable {
            reason: "Folders are not shortcuts.".into(),
        });
    }
    if let Some(exp) = expected
        && (!checked::same_object(item.stamp, exp) || item.stamp.modified != exp.modified)
    {
        return Err("Shortcut changed before inspection.".into());
    }
    if item.stamp.size > MAX_LNK_BYTES as u64 {
        return Ok(ShortcutStatus::Unverifiable {
            reason: "Shortcut exceeds the 1 MiB limit.".into(),
        });
    }
    let mut data = Vec::new();
    (&item.file)
        .take(MAX_LNK_BYTES as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| "Could not read shortcut file.".to_owned())?;
    if data.len() > MAX_LNK_BYTES {
        return Ok(ShortcutStatus::Unverifiable {
            reason: "Shortcut exceeds the 1 MiB limit.".into(),
        });
    }
    let after = checked::stamp(&item.file)?;
    if !checked::same_object(item.stamp, after) || item.stamp.modified != after.modified {
        return Err("Shortcut changed while being read.".into());
    }
    match parse_lnk_in_worker(&data, cancel)? {
        Ok(local) => Ok(check_local_target(&local)),
        Err(reason) => Ok(ShortcutStatus::Unverifiable { reason }),
    }
}

/// Direct pure helper exported for unit testing and D4 reuse.
pub fn parse_passive_for_check(data: &[u8]) -> LnkTarget {
    parse_lnk_local_target(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_lnk(local_base: Option<&str>, network: bool, unicode: bool) -> Vec<u8> {
        let clsid: [u8; 16] = [
            0x01, 0x14, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0xC0, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x46,
        ];
        let mut out = Vec::new();
        out.extend_from_slice(&0x4Cu32.to_le_bytes());
        out.extend_from_slice(&clsid);
        let flags: u32 = if local_base.is_some() || network {
            0x02
        } else {
            0x00
        };
        out.extend_from_slice(&flags.to_le_bytes());
        out.resize(76, 0);
        if let Some(base) = local_base {
            let mut info = Vec::new();
            let hdr_size = if unicode { 0x24u32 } else { 0x1Cu32 };
            info.resize(hdr_size as usize, 0);
            info[4..8].copy_from_slice(&hdr_size.to_le_bytes());
            let info_flags = if network { 0x02u32 } else { 0x01u32 };
            info[8..12].copy_from_slice(&info_flags.to_le_bytes());
            let base_off = info.len() as u32;
            if unicode {
                for u in base.encode_utf16() {
                    info.extend_from_slice(&u.to_le_bytes());
                }
                info.extend_from_slice(&0u16.to_le_bytes());
                let suf_off = info.len() as u32;
                info.extend_from_slice(&0u16.to_le_bytes());
                info[28..32].copy_from_slice(&base_off.to_le_bytes());
                info[32..36].copy_from_slice(&suf_off.to_le_bytes());
            } else {
                info.extend_from_slice(base.as_bytes());
                info.push(0);
                let suf_off = info.len() as u32;
                info.push(0);
                info[16..20].copy_from_slice(&base_off.to_le_bytes());
                info[24..28].copy_from_slice(&suf_off.to_le_bytes());
            }
            let total = info.len() as u32;
            info[0..4].copy_from_slice(&total.to_le_bytes());
            out.extend_from_slice(&info);
        }
        out
    }

    #[test]
    fn passive_lnk_distinguishes_local_missing_and_unverifiable() {
        let dir = tempfile::tempdir().unwrap();
        let existing = dir.path().join("present.txt");
        let missing = dir.path().join("gone.txt");
        std::fs::write(&existing, b"ok").unwrap();
        let existing_s = existing.to_string_lossy().replace('/', "\\");
        let missing_s = missing.to_string_lossy().replace('/', "\\");

        let valid_lnk = build_lnk(Some(&existing_s), false, true);
        assert_eq!(
            parse_lnk_local_target(&valid_lnk),
            LnkTarget::Local(existing_s.clone())
        );
        assert!(matches!(
            check_local_target(&existing_s),
            ShortcutStatus::ValidLocal { .. }
        ));

        let broken_lnk = build_lnk(Some(&missing_s), false, false);
        assert_eq!(
            parse_lnk_local_target(&broken_lnk),
            LnkTarget::Local(missing_s.clone())
        );
        assert!(matches!(
            check_local_target(&missing_s),
            ShortcutStatus::BrokenLocal { .. }
        ));

        // Network share, UNC path, missing LinkInfo, and malformed bytes are all Unverifiable.
        let net_lnk = build_lnk(Some(r"\\server\share\file.txt"), true, true);
        assert!(matches!(
            parse_lnk_local_target(&net_lnk),
            LnkTarget::Unverifiable(_)
        ));
        let unc_lnk = build_lnk(Some(r"\\server\share\file.txt"), false, true);
        assert!(matches!(
            parse_lnk_local_target(&unc_lnk),
            LnkTarget::Unverifiable(_)
        ));
        let no_info = build_lnk(None, false, false);
        assert!(matches!(
            parse_lnk_local_target(&no_info),
            LnkTarget::Unverifiable(_)
        ));
        assert!(matches!(
            parse_lnk_local_target(b"garbage"),
            LnkTarget::Unverifiable(_)
        ));
        assert!(matches!(
            check_local_target(r"\\server\share\gone.txt"),
            ShortcutStatus::Unverifiable { .. }
        ));

        // Junction ancestor is Unverifiable, never BrokenLocal.
        let real_dir = dir.path().join("real");
        let junc_dir = dir.path().join("junc");
        std::fs::create_dir(&real_dir).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&junc_dir, &real_dir])
            .output()
            .unwrap();
        assert!(made.status.success());
        let under_junc = junc_dir
            .join("missing.txt")
            .to_string_lossy()
            .replace('/', "\\");
        assert!(matches!(
            check_local_target(&under_junc),
            ShortcutStatus::Unverifiable { .. }
        ));
    }
}
