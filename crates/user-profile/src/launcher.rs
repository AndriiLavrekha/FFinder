//! Optional compact launcher mode store (`FFLNC\0\x01`, ADR 0017).
//!
//! Kept completely separate from the 0.7.0 `profile.ffprofile` schema so
//! ordinary preferences and downgrade readability remain untouched. Missing,
//! corrupt, or future-version files always default to `FullSearch` without
//! overwriting the file on disk.

use std::path::Path;

pub const LAUNCHER_MAGIC: &[u8; 7] = b"FFLNC\0\x01";
pub const MAX_LAUNCHER_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ShortcutMode {
    #[default]
    FullSearch,
    CompactLauncher,
}

impl ShortcutMode {
    #[must_use]
    pub fn encode(self) -> [u8; 8] {
        let mut out = [0u8; 8];
        out[..7].copy_from_slice(LAUNCHER_MAGIC);
        out[7] = match self {
            Self::FullSearch => 0,
            Self::CompactLauncher => 1,
        };
        out
    }

    /// Strictly decodes `FFLNC\0\x01`. Corrupt or future files return `Err`.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_LAUNCHER_BYTES {
            return Err("Launcher mode file exceeds safety limit.".into());
        }
        let Some(rest) = bytes.strip_prefix(LAUNCHER_MAGIC) else {
            return Err("Unsupported or corrupt launcher mode file.".into());
        };
        match rest {
            [0] => Ok(Self::FullSearch),
            [1] => Ok(Self::CompactLauncher),
            _ => Err("Unknown launcher mode value.".into()),
        }
    }

    /// Loads `ShortcutMode` from `path`, defaulting to `FullSearch` without
    /// modifying or overwriting missing, corrupt, or future files.
    #[must_use]
    pub fn load_or_default(path: &Path) -> (Self, Option<&'static str>) {
        let Ok(meta) = std::fs::symlink_metadata(path) else {
            return (Self::FullSearch, None);
        };
        if !meta.is_file() || meta.len() > MAX_LAUNCHER_BYTES as u64 {
            return (
                Self::FullSearch,
                Some("Launcher mode file is invalid; using full search."),
            );
        }
        match std::fs::read(path)
            .map_err(|_| ())
            .and_then(|b| Self::decode(&b).map_err(|_| ()))
        {
            Ok(mode) => (mode, None),
            Err(()) => (
                Self::FullSearch,
                Some(
                    "Launcher mode file is unreadable or from a newer version; using full search.",
                ),
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_mode_defaults_safely_on_missing_corrupt_and_future() {
        let dir = std::env::temp_dir().join(format!("ffinder-lnc-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("launcher");
        assert_eq!(
            ShortcutMode::load_or_default(&path),
            (ShortcutMode::FullSearch, None)
        );

        std::fs::write(&path, ShortcutMode::CompactLauncher.encode()).unwrap();
        assert_eq!(
            ShortcutMode::load_or_default(&path),
            (ShortcutMode::CompactLauncher, None)
        );

        // Corrupt bytes do not get overwritten.
        std::fs::write(&path, b"garbage").unwrap();
        let (mode, warn) = ShortcutMode::load_or_default(&path);
        assert_eq!(mode, ShortcutMode::FullSearch);
        assert!(warn.is_some());
        assert_eq!(std::fs::read(&path).unwrap(), b"garbage");

        // Future version does not get overwritten.
        let future = b"FFLNC\0\x02\x01";
        std::fs::write(&path, future).unwrap();
        let (mode, warn) = ShortcutMode::load_or_default(&path);
        assert_eq!(mode, ShortcutMode::FullSearch);
        assert!(warn.is_some());
        assert_eq!(std::fs::read(&path).unwrap(), future);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
