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

/// Returns `None` when only a full scan gives a trustworthy answer.
#[must_use]
pub fn recheck_paths(
    config: &FolderRootConfig,
    options: &FolderScanOptions,
    cancellation: &FolderScanCancellation,
    cache_directory: Option<&Path>,
    paths: &ChangedPaths,
) -> Option<Vec<PathCheck>> {
    let paths = resolve_short_names(&config.root_path, paths)?;
    recheck_real_paths(config, options, cancellation, cache_directory, &paths)
}

/// Like `recheck_paths`, for real names from the file system. `moved` folders
/// are read with everything inside, `parents` only one level deep.
#[must_use]
pub fn recheck_folders(
    config: &FolderRootConfig,
    options: &FolderScanOptions,
    cancellation: &FolderScanCancellation,
    cache_directory: Option<&Path>,
    parents: &[PathBuf],
    moved: &[PathBuf],
) -> Option<Vec<PathCheck>> {
    let moved = moved.iter().map(|path| (path.clone(), true)).collect();
    let mut checks = recheck_real_paths(config, options, cancellation, cache_directory, &moved)?;
    let mut known: BTreeMap<String, bool> = checks
        .iter()
        .map(|check| (check.path.clone(), check.contents))
        .collect();
    let exclusions = folded_exclusions(config);
    let lister = Lister {
        config,
        exclusions: &exclusions,
        cancellation,
        cache_directory,
    };
    let source = Arc::new(SearchResultSource::folder_root(config.id.as_str()));
    for folder in parents {
        cancellation.check().ok()?;
        let relative = folder.strip_prefix(&config.root_path).ok()?;
        let depth = relative.components().count();
        let path = slash_path(folder).trim_end_matches('/').to_owned();
        if known.get(&path) == Some(&true)
            || depth > options.max_depth
            || !is_listed(config, &exclusions, cache_directory, relative)?
        {
            continue;
        }
        let one_level = FolderScanOptions {
            max_depth: depth,
            ..*options
        };
        let mut scanner = FolderScanner {
            on_file: &mut |_| {},
            lister,
            ahead: None,
            options: &one_level,
            documents: FolderRows::default(),
            limit_reached: false,
            next_item_id: 0,
            budget: ffinder_query_engine::INDEX_BYTES_BUDGET,
            full: false,
            source: Arc::clone(&source),
        };
        match scanner.scan_dir(folder, depth) {
            Ok(()) => {}
            Err(FolderScanError::Cancelled) => return None,
            // It is gone or not readable. Its parent changed too if so.
            Err(FolderScanError::Io { .. }) => continue,
        }
        if known.len() + scanner.documents.len() > MAX_CHECKS {
            return None;
        }
        // The root has no row of its own.
        let own = match depth {
            0 => None,
            _ => {
                let Ok(metadata) = fs::symlink_metadata(folder) else {
                    continue;
                };
                let name = folder.file_name()?.to_str()?;
                let id = ItemId::new(0);
                Some(document(
                    id,
                    folder,
                    name,
                    ItemKind::Directory,
                    &metadata,
                    &source,
                )?)
            }
        };
        // The listing of its own parent may have reported this folder before.
        checks.push(PathCheck {
            path: path.clone(),
            document: own,
            contents: false,
            children: true,
        });
        known.insert(path, false);
        for document in scanner.documents.documents() {
            if !known.contains_key(document.path()) {
                known.insert(document.path().to_owned(), false);
                checks.push(PathCheck {
                    path: document.path().to_owned(),
                    document: Some(document),
                    contents: false,
                    children: false,
                });
            }
        }
    }
    config.root_path.is_dir().then_some(checks)
}

/// More rows than this are left to a full scan.
const MAX_CHECKS: usize = 500_000;

impl FolderRootConfig {
    /// Apply scan rules without touching the file. A removed file may have no
    /// metadata left, and an ambiguous short name could mask an exclusion.
    #[must_use]
    pub fn allows_history_path(&self, path: &Path, cache: Option<&Path>) -> bool {
        let Ok(relative) = path.strip_prefix(&self.root_path) else {
            return false;
        };
        let Some(name) = relative.file_name().and_then(|name| name.to_str()) else {
            return false;
        };
        if relative.components().count() > FolderScanOptions::default().max_depth + 1
            || relative.components().any(|component| match component {
                std::path::Component::Normal(part) => part.to_str().is_none_or(may_be_short_name),
                _ => true,
            })
            || is_cache_directory(path, cache)
        {
            return false;
        }
        let relative_text = relative_slash_path(&self.root_path, path);
        (self.include_rules.is_empty()
            || self
                .include_rules
                .iter()
                .any(|rule| rule.matches(&relative_text, name)))
            && is_listed(self, &folded_exclusions(self), cache, relative) == Some(true)
    }
}

/// Whether a full scan would list this path. `None` if its name is not valid
/// text.
fn is_listed(
    config: &FolderRootConfig,
    exclusions: &[FolderRule],
    cache_directory: Option<&Path>,
    relative: &Path,
) -> Option<bool> {
    let mut current = config.root_path.clone();
    for component in relative.components() {
        let name = component.as_os_str().to_str()?;
        // `current` is still the parent. The scanner lists the cache folder
        // itself but never its contents.
        if is_cache_directory(&current, cache_directory) {
            return Some(false);
        }
        current.push(name);
        if is_excluded(
            exclusions,
            &relative_slash_path(&config.root_path, &current),
            name,
        ) {
            return Some(false);
        }
    }
    Some(true)
}

fn recheck_real_paths(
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
    let lister = Lister {
        config,
        exclusions: &exclusions,
        cancellation,
        cache_directory,
    };
    let source = Arc::new(SearchResultSource::folder_root(config.id.as_str()));
    let mut checks = Vec::new();
    // Paths are sorted, so a folder comes before everything inside it.
    let mut listed: Option<&Path> = None;
    for (path, &moved) in paths {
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
        if !is_listed(config, &exclusions, cache_directory, relative)? {
            continue;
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
            children: false,
        });
        if contents {
            listed = Some(path);
            let mut scanner = FolderScanner {
                on_file: &mut |_| {},
                lister,
                ahead: None,
                options,
                documents: FolderRows::default(),
                limit_reached: false,
                next_item_id: 0,
                budget: ffinder_query_engine::INDEX_BYTES_BUDGET,
                full: false,
                source: Arc::clone(&source),
            };
            match scanner.scan_dir(path, depth) {
                Err(FolderScanError::Cancelled) => return None,
                // Like a full scan, list an unreadable folder without contents.
                Err(FolderScanError::Io { .. }) | Ok(()) => {}
            }
            if scanner.is_full() {
                return None;
            }
            checks.extend(scanner.documents.documents().map(|document| PathCheck {
                path: document.path().to_owned(),
                contents: document.is_folder(),
                children: false,
                document: Some(document),
            }));
        }
    }
    // An unavailable root makes every path look deleted.
    config.root_path.is_dir().then_some(checks)
}
