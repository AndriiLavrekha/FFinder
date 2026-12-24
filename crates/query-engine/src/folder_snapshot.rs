//! Disposable, versioned search partitions. Only a complete decode can be
//! published. Every count is bounded before allocation and every name and
//! folder number must refer to an earlier entry. The checksum detects corruption.
use super::*;
use ffinder_core_model::SegmentPayloadChecksum;
use std::path::Path;

const MAGIC: &[u8; 8] = b"FFIDX004";
pub const MAX_FOLDER_SNAPSHOT_BYTES: usize = 512 * 1024 * 1024;

fn put_u32(output: &mut Vec<u8>, n: usize) -> Option<()> {
    output.extend_from_slice(&u32::try_from(n).ok()?.to_le_bytes());
    Some(())
}
fn put_text(output: &mut Vec<u8>, text: &str) -> Option<()> {
    put_u32(output, text.len())?;
    output.extend_from_slice(text.as_bytes());
    Some(())
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }
    fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
    }
    fn u64(&mut self) -> Option<u64> {
        Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
    }
    fn text(&mut self) -> Option<&'a str> {
        let len = self.u32()? as usize;
        std::str::from_utf8(self.take(len)?).ok()
    }
    /// Reads a count of items that take at least `size` bytes each.
    fn count(&mut self, size: usize) -> Option<usize> {
        let count = self.u32()? as usize;
        (count <= self.0.len() / size).then_some(count)
    }
}

/// What is known about the rows of a folder when they are saved.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct SavedState {
    /// Change journal ID and position. The rows include every earlier change.
    pub journal: Option<(u64, i64)>,
    /// The last full scan, in seconds since 1970.
    pub scanned_at: u64,
    /// That scan could not read everything.
    pub partial: bool,
}

/// Identifies one saved folder. An update names the snapshot it belongs to.
#[must_use]
pub fn snapshot_key(bytes: &[u8]) -> Option<u64> {
    Some(u64::from_le_bytes(bytes.last_chunk::<8>().copied()?))
}

fn encode(
    part: &Partition,
    config: &str,
    state: &SavedState,
    main: u64,
    hidden: &[u32],
) -> Option<Vec<u8>> {
    let rows = &part.rows;
    // Each value below is at least as large in memory.
    if !rows.aliases.is_empty() || rows.bytes() > MAX_FOLDER_SNAPSHOT_BYTES {
        return None;
    }
    let mut bytes = Vec::from(*MAGIC);
    put_text(&mut bytes, config)?;
    let (journal, usn) = state.journal.unwrap_or_default();
    bytes.push(u8::from(state.journal.is_some()) | u8::from(state.partial) << 1);
    bytes.extend_from_slice(&journal.to_le_bytes());
    bytes.extend_from_slice(&usn.to_le_bytes());
    bytes.extend_from_slice(&state.scanned_at.to_le_bytes());
    bytes.extend_from_slice(&main.to_le_bytes());
    put_u32(&mut bytes, hidden.len())?;
    for row in hidden {
        bytes.extend_from_slice(&row.to_le_bytes());
    }
    put_u32(&mut bytes, rows.names.len())?;
    for name in 0..rows.names.len() as u32 {
        put_text(&mut bytes, rows.names.original(name))?;
    }
    put_u32(&mut bytes, rows.folder_parents.len())?;
    for (parent, name) in rows.folder_parents.iter().zip(&rows.folder_names) {
        bytes.extend_from_slice(&parent.to_le_bytes());
        bytes.extend_from_slice(&name.to_le_bytes());
    }
    put_u32(&mut bytes, rows.len())?;
    for row in 0..rows.len() {
        for number in [
            rows.folders[row],
            rows.row_names[row],
            rows.days[row],
            rows.modified[row],
            rows.created[row],
        ] {
            bytes.extend_from_slice(&number.to_le_bytes());
        }
        bytes.extend_from_slice(&rows.sizes[row].to_le_bytes());
        bytes.extend_from_slice(&rows.id(row as u32).get().to_le_bytes());
        bytes.push(match rows.kinds[row] {
            ItemKind::File => 1,
            ItemKind::Directory => 2,
            ItemKind::Other => 3,
        });
    }
    let checksum = SegmentPayloadChecksum::from_bytes(&bytes);
    bytes.extend_from_slice(&checksum.get().to_le_bytes());
    (bytes.len() <= MAX_FOLDER_SNAPSHOT_BYTES).then_some(bytes)
}

/// The checked contents of one saved file.
struct Decoded {
    state: SavedState,
    main: u64,
    hidden: Vec<u32>,
    rows: FolderRows,
}

fn decode(
    bytes: &[u8],
    id: &str,
    root: &Path,
    config: &str,
    budget: usize,
    max_entries: usize,
) -> Option<Decoded> {
    if bytes.len() > MAX_FOLDER_SNAPSHOT_BYTES {
        return None;
    }
    let (payload, tail) = bytes.split_at_checked(bytes.len().checked_sub(8)?)?;
    if SegmentPayloadChecksum::from_bytes(payload).get()
        != u64::from_le_bytes(tail.try_into().ok()?)
    {
        return None;
    }
    let mut data = Reader(payload);
    if data.take(MAGIC.len())? != MAGIC || data.text()? != config {
        return None;
    }
    let flags = data.take(1)?[0];
    let journal = (data.u64()?, data.u64()? as i64);
    let state = SavedState {
        journal: (flags & 1 != 0).then_some(journal),
        scanned_at: data.u64()?,
        partial: flags & 2 != 0,
    };
    let main = data.u64()?;
    let hidden = data.count(4)?;
    let hidden = (0..hidden).map(|_| data.u32()).collect::<Option<_>>()?;
    let mut folder_rows = FolderRows::default();
    let rows = &mut folder_rows.rows;
    rows.source = Arc::new(SearchResultSource::folder_root(id));
    // The first name and folder are empty and exist already.
    let names = data.count(4)?;
    for at in 0..names {
        let name = data.text()?;
        if name.is_empty() != (at == 0) || name.contains('\0') || rows.bytes() > budget {
            return None;
        }
        if at > 0 {
            rows.names.push(name);
        }
    }
    // A name of a file or folder, without any path syntax.
    let plain = |name: &str| !matches!(name, "" | "." | "..") && !name.contains(['/', '\\']);
    let mut root = root.to_str()?.replace('\\', "/");
    if !root.ends_with('/') {
        root.push('/');
    }
    let folders = data.count(8)?;
    let mut inside = vec![false];
    for folder in 0..folders as u32 {
        let (parent, name) = (data.u32()?, data.u32()?);
        if folder == 0 {
            if (parent, name) != (0, 0) {
                return None;
            }
            continue;
        }
        if parent >= folder || name as usize >= names || rows.bytes() > budget {
            return None;
        }
        rows.folder_parents.push(parent);
        rows.folder_names.push(name);
        inside.push(if inside[parent as usize] {
            plain(rows.names.original(name).strip_suffix('/')?).then_some(true)?
        } else {
            // Only the folders that lead to the root are outside of it.
            let path = rows.folder_path(folder);
            if !root.starts_with(&path) {
                return None;
            }
            path == root
        });
    }
    let count = data.count(37)?;
    if count > max_entries || rows.bytes() + count * 45 > budget {
        return None;
    }
    for _ in 0..count {
        let (folder, name) = (data.u32()?, data.u32()?);
        if !*inside.get(folder as usize)?
            || name as usize >= names
            || !plain(rows.names.original(name))
        {
            return None;
        }
        rows.folders.push(folder);
        rows.row_names.push(name);
        rows.days.push(data.u32()?);
        rows.modified.push(data.u32()?);
        rows.created.push(data.u32()?);
        rows.sizes.push(data.u64()?);
        rows.ids.push(data.u64()?);
        rows.kinds.push(match data.take(1)?[0] {
            1 => ItemKind::File,
            2 => ItemKind::Directory,
            3 => ItemKind::Other,
            _ => return None,
        });
    }
    if !data.0.is_empty() {
        return None;
    }
    Some(Decoded {
        state,
        main,
        hidden,
        rows: folder_rows,
    })
}

impl QueryEngine {
    fn folder_parts(&self, id: &str) -> (Option<usize>, Option<usize>) {
        let mut parts =
            (0..self.partitions.len()).filter(|&at| self.partitions[at].folder_id() == Some(id));
        (parts.next(), parts.next())
    }

    /// Remembers that the main rows of this folder are saved under `key`.
    pub fn mark_saved(&self, id: &str, key: u64) {
        if let (Some(main), _) = self.folder_parts(id) {
            self.partitions[main].saved_as.store(key, Ordering::Relaxed);
        }
    }

    /// Whether `encode_update` is enough to save the current rows.
    #[must_use]
    pub fn is_saved(&self, id: &str) -> bool {
        let (main, _) = self.folder_parts(id);
        main.is_some_and(|at| self.partitions[at].saved_as.load(Ordering::Relaxed) != 0)
    }

    /// Only the changes since the main rows were saved.
    #[must_use]
    pub fn encode_update(&self, id: &str, config: &str, state: &SavedState) -> Option<Vec<u8>> {
        let (main, overlay) = self.folder_parts(id);
        let main = &self.partitions[main?];
        let key = main.saved_as.load(Ordering::Relaxed);
        if key == 0 {
            return None;
        }
        let none = Partition::build(FolderRows::default());
        let overlay = overlay.map_or(&none, |at| &self.partitions[at]);
        encode(overlay, config, state, key, &main.hidden)
    }

    /// Applies a saved update to a folder that was just restored.
    #[must_use]
    pub fn restore_update(
        &self,
        id: &str,
        root: &Path,
        config: &str,
        bytes: &[u8],
        max_entries: usize,
    ) -> Option<(Self, SavedState)> {
        let (Some(at), None) = self.folder_parts(id) else {
            return None;
        };
        let main = &self.partitions[at];
        let budget = INDEX_BYTES_BUDGET.saturating_sub(self.estimated_bytes());
        let update = decode(bytes, id, root, config, budget, max_entries)?;
        if update.main == 0
            || update.main != main.saved_as.load(Ordering::Relaxed)
            || !update.hidden.is_sorted_by(|a, b| a < b)
            || update
                .hidden
                .last()
                .is_some_and(|row| *row as usize >= main.rows.len())
        {
            return None;
        }
        let mut hidden = update.hidden.iter().copied().peekable();
        let files = main.files.iter().copied().filter(|row| {
            while hidden.next_if(|next| next < row).is_some() {}
            hidden.peek() != Some(row)
        });
        let files = files.collect();
        let mut is_hidden = vec![false; main.rows.len()];
        for row in &update.hidden {
            is_hidden[*row as usize] = true;
        }
        let visible = (0..main.rows.len() as u32).filter(|row| !is_hidden[*row as usize]);
        let mut folder_sizes = main.folder_sizes.counted(&main.rows, visible);
        let overlay = (!update.rows.is_empty()).then(|| {
            let mut overlay = Partition::build(update.rows);
            folder_sizes.join(&main.rows, &mut overlay.folder_sizes, &overlay.rows);
            Arc::new(overlay)
        });
        let mut partitions = self.partitions.clone();
        partitions[at] = Arc::new(Partition {
            folder_sizes,
            estimated_bytes: main.estimated_bytes,
            provisional: update.state.journal.is_none(),
            files,
            hidden: update.hidden,
            sorted: Mutex::default(),
            saved_as: Arc::clone(&main.saved_as),
            rows: Arc::clone(&main.rows),
        });
        if let Some(overlay) = overlay {
            partitions.insert(at + 1, overlay);
        }
        let engine = Self {
            generation: self.generation,
            partitions,
        };
        Some((engine, update.state))
    }

    /// The caller supplies the canonical single-root configuration, including rules.
    #[must_use]
    pub fn encode_folder(&self, id: &str, config: &str, state: &SavedState) -> Option<Vec<u8>> {
        let (main, None) = self.folder_parts(id) else {
            return None;
        };
        let part = &self.partitions[main?];
        if !part.hidden.is_empty() {
            return None;
        }
        encode(part, config, state, 0, &[])
    }

    /// Restore a configured root into a new snapshot without walking the
    /// filesystem. Existing roots win.
    #[must_use]
    pub fn restore_folder(
        &self,
        generation: SnapshotGeneration,
        id: &str,
        root: &Path,
        config: &str,
        bytes: &[u8],
        max_entries: usize,
    ) -> Option<(Self, SavedState)> {
        if self.folder_parts(id).0.is_some() {
            return None;
        }
        let saved = decode(
            bytes,
            id,
            root,
            config,
            self.available_budget(id),
            max_entries,
        )?;
        if saved.main != 0 || !saved.hidden.is_empty() || saved.rows.is_empty() {
            return None;
        }
        let mut partition = Partition::build(saved.rows);
        // Without a journal position, only a full scan can confirm the rows.
        partition.provisional = saved.state.journal.is_none();
        partition.saved_as = Arc::new(snapshot_key(bytes)?.into());
        let mut partitions = self.partitions.clone();
        partitions.push(Arc::new(partition));
        let engine = Self {
            generation,
            partitions,
        };
        Some((engine, saved.state))
    }
}
