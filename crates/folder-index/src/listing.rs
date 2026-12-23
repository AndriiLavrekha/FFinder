//! Reads folders ahead of the scanner on a few threads.
//!
//! The scanner still visits folders one by one in path order, so results do
//! not depend on timing. It reads a folder itself if no thread has started it.
use super::*;
use std::collections::{HashMap, HashSet};
use std::sync::{Condvar, Mutex, MutexGuard};

/// Folders and entries that may wait for the scanner. This bounds the extra
/// memory.
const MAX_WAITING: usize = 100_000;

pub(super) struct Entry {
    pub path: PathBuf,
    pub relative: String,
    pub name: String,
    pub metadata: fs::Metadata,
}

pub(super) struct Listing {
    pub entries: Vec<Entry>,
    /// Entries in index order. `true` stands for everything inside a folder,
    /// which can have other entries between it and the folder itself.
    pub order: Vec<(usize, bool)>,
    /// Some entries could not be read.
    pub incomplete: bool,
}

#[derive(Clone, Copy)]
pub(super) struct Lister<'a> {
    pub config: &'a FolderRootConfig,
    pub exclusions: &'a [FolderRule],
    pub cancellation: &'a FolderScanCancellation,
    pub cache_directory: Option<&'a Path>,
}

impl Lister<'_> {
    pub fn list(&self, dir: &Path) -> Result<Listing, FolderScanError> {
        // Close the listing before going deeper. Windows refuses to rename a
        // folder while anything inside it is open.
        let found: Vec<_> = fs::read_dir(dir)
            .map_err(|source| FolderScanError::Io {
                operation: "read_dir",
                path: dir.to_path_buf(),
                source,
            })?
            .collect();
        let mut entries = Vec::with_capacity(found.len());
        let mut incomplete = false;
        for entry in found {
            self.cancellation.check()?;
            let Ok(entry) = entry else {
                incomplete = true;
                continue;
            };
            let path = entry.path();
            let relative = relative_slash_path(self.config.root_path(), &path);
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_owned();
            if is_excluded(self.exclusions, &relative, &name) {
                continue;
            }
            let Ok(metadata) = entry.metadata() else {
                incomplete = true;
                continue;
            };
            entries.push(Entry {
                path,
                relative,
                name,
                metadata,
            });
        }
        let mut order = Vec::with_capacity(entries.len());
        for (at, entry) in entries.iter().enumerate() {
            order.push((entry_order(&entry.name, false), at, false));
            if entry.metadata.is_dir() {
                order.push((entry_order(&entry.name, true), at, true));
            }
        }
        order.sort_unstable();
        let order = order
            .into_iter()
            .map(|(_, at, contents)| (at, contents))
            .collect();
        Ok(Listing {
            entries,
            order,
            incomplete,
        })
    }
}

fn size(listing: &Result<Listing, FolderScanError>) -> usize {
    1 + listing.as_ref().map_or(0, |listing| listing.entries.len())
}

#[derive(Default)]
struct State {
    /// Folders to read with their depth, the next one last.
    waiting: Vec<(PathBuf, usize)>,
    reading: HashSet<PathBuf>,
    ready: HashMap<PathBuf, Result<Listing, FolderScanError>>,
    ready_size: usize,
    finished: bool,
}

pub(super) struct ReadAhead<'a> {
    lister: Lister<'a>,
    max_depth: usize,
    state: Mutex<State>,
    work: Condvar,
    done: Condvar,
}

impl<'a> ReadAhead<'a> {
    pub fn new(lister: Lister<'a>, max_depth: usize) -> Self {
        Self {
            lister,
            max_depth,
            state: Mutex::default(),
            work: Condvar::new(),
            done: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn queue_folders(&self, state: &mut State, listing: &Listing, depth: usize) {
        if depth >= self.max_depth {
            return;
        }
        for (at, contents) in listing.order.iter().rev() {
            let path = &listing.entries[*at].path;
            if *contents && !is_cache_directory(path, self.lister.cache_directory) {
                state.waiting.push((path.clone(), depth + 1));
            }
        }
        self.work.notify_all();
    }

    /// Reads folders until `finish` is called.
    pub fn run(&self) {
        let mut state = self.lock();
        while !state.finished {
            if state.ready_size >= MAX_WAITING {
                state = self.work.wait(state).unwrap_or_else(|e| e.into_inner());
                continue;
            }
            let Some((path, depth)) = state.waiting.pop() else {
                state = self.work.wait(state).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            state.reading.insert(path.clone());
            drop(state);
            let listing = self.lister.list(&path);
            state = self.lock();
            if let Ok(listing) = &listing {
                self.queue_folders(&mut state, listing, depth);
            }
            state.ready_size += size(&listing);
            state.reading.remove(&path);
            state.ready.insert(path, listing);
            self.done.notify_all();
        }
    }

    /// The listing of the next folder in path order.
    pub fn take(&self, dir: &Path, depth: usize) -> Result<Listing, FolderScanError> {
        let mut state = self.lock();
        while state.reading.contains(dir) {
            state = self.done.wait(state).unwrap_or_else(|e| e.into_inner());
        }
        if let Some(listing) = state.ready.remove(dir) {
            state.ready_size -= size(&listing);
            self.work.notify_all();
            return listing;
        }
        // The next folder in path order is always near the end.
        if let Some(at) = state.waiting.iter().rposition(|(path, _)| path == dir) {
            state.waiting.remove(at);
        }
        drop(state);
        let listing = self.lister.list(dir)?;
        self.queue_folders(&mut self.lock(), &listing, depth);
        Ok(listing)
    }
}

/// Stops the threads, also when the scanner returns early or panics.
pub(super) struct Finish<'a, 'b>(pub &'a ReadAhead<'b>);

impl Drop for Finish<'_, '_> {
    fn drop(&mut self) {
        self.0.lock().finished = true;
        self.0.work.notify_all();
    }
}
