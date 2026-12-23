//! Reads single changed paths with the same rules as a full scan.
use super::*;
use ffinder_query_engine::PathCheck;
use std::collections::BTreeMap;

/// Changed paths. `true` marks one that was created, moved or removed. If it
/// is a folder, everything inside it may differ too.
pub type ChangedPaths = BTreeMap<PathBuf, bool>;

/// Windows may report either name of a file that also has a short name.
fn may_be_short_name(name: &str) -> bool {
    name.as_bytes()
        .windows(2)
        .any(|pair| pair[0] == b'~' && pair[1].is_ascii_digit())
}

/// Returns `None` when only a full scan gives a trustworthy answer.
/// Replaces a possible short name with the folder that holds it, because a
/// listing shows the real names. `None` when that would be the whole root.
fn resolve_short_names(root: &Path, paths: &ChangedPaths) -> Option<ChangedPaths> {
    let mut resolved = ChangedPaths::new();
    for (path, &moved) in paths {
        let mut folder = root.to_path_buf();
        let mut short = false;
        for component in path.strip_prefix(root).ok()?.components() {
            let name = component.as_os_str().to_str()?;
            short = may_be_short_name(name);
            if short {
                break;
            }
            folder.push(name);
        }
        if short && folder == root {
            return None;
        }
        *resolved.entry(folder).or_default() |= moved || short;
    }
    Some(resolved)
}

#[must_use]
pub fn recheck_paths(
    config: &FolderRootConfig,
    options: &FolderScanOptions,
    cancellation: &FolderScanCancellation,
    cache_directory: Option<&Path>,
    paths: &ChangedPaths,
) -> Option<Vec<PathCheck>> {
    // A folder that no include rule matches is not indexed, so the index
    // cannot show which rows it used to contain.
    if !config.include_rules.is_empty() {
        return None;
    }
    let exclusions = folded_exclusions(config);
    let source = Arc::new(SearchResultSource::folder_root(config.id.as_str()));
    let paths = resolve_short_names(&config.root_path, paths)?;
    let mut checks = Vec::new();
    // Paths are sorted, so a folder comes before everything inside it.
    let mut listed: Option<&Path> = None;
    'paths: for (path, &moved) in &paths {
        cancellation.check().ok()?;
        if listed.is_some_and(|folder| path.starts_with(folder)) {
            continue;
        }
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
            // A full scan cannot list this path either. Windows edits some
            // of these files all the time, so asking for one never ends.
            Err(error) if error.kind() == std::io::ErrorKind::PermissionDenied => continue,
            Err(_) => return None,
        };
        let contents = moved && matches!(found, Some((ItemKind::Directory, _)));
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
            contents,
        });
        if contents {
            listed = Some(path);
            let mut scanner = FolderScanner {
                on_file: &mut |_| {},
                exclusions: exclusions.clone(),
                config,
                options,
                cancellation,
                documents: Vec::new(),
                limit_reached: false,
                next_item_id: 0,
                remaining_bytes: ffinder_query_engine::INDEX_BYTES_BUDGET,
                cache_directory,
                source: Arc::clone(&source),
            };
            match scanner.scan_dir(path, depth) {
                Err(FolderScanError::Cancelled) => return None,
                // Like a full scan, list an unreadable folder without contents.
                Err(FolderScanError::Io { .. }) | Ok(()) => {}
            }
            if scanner.documents.len() >= options.max_entries || scanner.remaining_bytes == 0 {
                return None;
            }
            checks.extend(scanner.documents.into_iter().map(|document| PathCheck {
                path: document.path().to_owned(),
                contents: document.is_folder(),
                document: Some(document),
            }));
        }
    }
    // An unavailable root makes every path look deleted.
    config.root_path.is_dir().then_some(checks)
}
