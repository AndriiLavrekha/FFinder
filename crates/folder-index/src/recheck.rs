//! Reads single changed paths with the same rules as a full scan.
use super::*;
use ffinder_query_engine::PathCheck;

/// Windows may report either name of a file that also has a short name.
fn may_be_short_name(name: &str) -> bool {
    name.as_bytes()
        .windows(2)
        .any(|pair| pair[0] == b'~' && pair[1].is_ascii_digit())
}

/// Returns `None` when only a full scan gives a trustworthy answer.
#[must_use]
pub fn recheck_paths(
    config: &FolderRootConfig,
    options: &FolderScanOptions,
    cancellation: &FolderScanCancellation,
    cache_directory: Option<&Path>,
    paths: &[PathBuf],
) -> Option<Vec<PathCheck>> {
    // A new folder that no include rule matches is not indexed, so the index
    // cannot show that its contents still need a scan.
    if !config.include_rules.is_empty() {
        return None;
    }
    let exclusions = folded_exclusions(config);
    let source = Arc::new(SearchResultSource::folder_root(config.id.as_str()));
    let mut checks = Vec::new();
    'paths: for path in paths {
        cancellation.check().ok()?;
        let relative = path.strip_prefix(&config.root_path).ok()?;
        let depth = relative.components().count();
        if depth == 0 {
            continue;
        }
        if depth - 1 > options.max_depth {
            return None;
        }
        let mut current = config.root_path.clone();
        for component in relative.components() {
            let name = component.as_os_str().to_str()?;
            if may_be_short_name(name) {
                return None;
            }
            // `current` is still the parent. The scanner lists the cache
            // folder itself but never its contents.
            if is_cache_directory(&current, cache_directory) {
                continue 'paths;
            }
            current.push(name);
            let relative = relative_slash_path(&config.root_path, &current);
            if is_excluded(&exclusions, &relative, name) {
                continue 'paths;
            }
        }
        let name = path.file_name()?.to_str()?;
        let found = match fs::symlink_metadata(path) {
            Ok(metadata) if metadata.is_dir() => Some((ItemKind::Directory, metadata)),
            Ok(metadata) if metadata.is_file() => Some((ItemKind::File, metadata)),
            Ok(_) => None,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => return None,
        };
        let document = match found {
            // The index assigns the real row ID.
            Some((kind, metadata)) => Some(document(
                ItemId::new(0),
                path,
                name,
                kind,
                &metadata,
                &source,
            )?),
            None => None,
        };
        checks.push(PathCheck {
            path: slash_path(path),
            document,
        });
    }
    // An unavailable root makes every path look deleted.
    config.root_path.is_dir().then_some(checks)
}
