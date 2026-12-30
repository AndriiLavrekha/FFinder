//! Safe values for a reviewed batch. Windows handles remain with the host.
use crate::FileStamp;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Rename,
    Copy,
    Move,
    Undo,
    Finish,
    Restore,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeInput {
    pub source: String,
    /// Full path, including the reviewed leaf name.
    pub destination: String,
    pub expected: Option<FileStamp>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRow {
    pub source: String,
    pub destination: String,
    pub stamp: Option<FileStamp>,
    /// None means ready in previews and verified completion in reports.
    pub blocked: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RootExclusions {
    pub root_path: String,
    pub rules: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangePlan {
    pub id: u128,
    pub kind: ChangeKind,
    pub rows: Vec<ChangeRow>,
    /// Opaque host snapshot. Never persisted by the UI.
    pub snapshot: Vec<u8>,
    /// Sample of paths skipped because of index exclusions (capped at 1,000).
    pub excluded: Vec<String>,
    /// Exact count of entries skipped because of index exclusions.
    pub excluded_count: usize,
    /// Warnings shown when covering root exclusions could not be loaded.
    pub exclusion_warnings: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeReport {
    pub rows: Vec<ChangeRow>,
    pub pending: bool,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangeStatus {
    pub undo: bool,
    pub pending: bool,
    pub pending_id: Option<u128>,
}

pub use ffinder_user_profile::collections::validate_file_name;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_device_names_streams_and_escapes() {
        for name in [
            "", ".", "..", "aux.dat", "NUL .jpg", "COM¹", "lpt3.txt", r"C:\docs", "s:a", "x ",
            "a.", "a/b", "f\n",
        ] {
            assert!(validate_file_name(name).is_err(), "{name:?}");
        }
        assert!(validate_file_name(".env").is_ok());
    }
}
