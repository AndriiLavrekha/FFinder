//! Explorer supplies a directory as one literal argument. Never add an index root.
use ffinder_winfs_usn::{DriveRoot, DriveType, classify_drive_root};

fn folder_query(
    path: &str,
    local: impl FnOnce(&DriveRoot) -> bool,
) -> Result<String, &'static str> {
    let bad = "Choose a local folder to search.";
    let drive = DriveRoot::new(path.get(..3).ok_or(bad)?).map_err(|_| bad)?;
    if path.len() > 8192
        || path.contains(|c: char| c.is_control() || c == '"')
        || path[3..].contains(':')
        || path.split(['/', '\\']).any(|s| matches!(s, ".." | "."))
        || !local(&drive)
    {
        return Err(bad);
    }
    Ok(format!("within:\"{path}\" "))
}

pub fn explorer_query(path: &str) -> Result<String, &'static str> {
    folder_query(path, |root| {
        matches!(
            classify_drive_root(root),
            Ok(DriveType::Fixed | DriveType::Removable)
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_only_accepts_a_single_local_folder_argument() {
        let local = |_: &ffinder_winfs_usn::DriveRoot| true;
        for path in [
            r"C:\My Files, 2026\日本語",
            r"C:\A & B\data (1)",
            r"C:\100%",
        ] {
            let query = folder_query(path, local).unwrap();
            assert_eq!(query, format!("within:\"{path}\" "));
            assert!(ffinder_query_engine::parse_query(&query).is_ok());
            assert!(folder_query(path, |_| false).is_err());
        }
        for path in [
            r"C:local",
            r"relative",
            r"\\server\share",
            r"\\?\C:\path",
            r"C:\..\Other",
            r#"C:\bad" ext:exe"#,
            r"C:\f:stream",
            "C:\\bad\nname",
        ] {
            assert!(folder_query(path, local).is_err(), "{path}");
        }
    }
}
