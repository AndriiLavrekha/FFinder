//! Disposable, versioned search partitions. Only a complete decode can be
//! published. Every count is bounded before allocation and every name and
//! folder number must refer to an earlier entry. The checksum detects corruption.
use super::*;
use ffinder_core_model::SegmentPayloadChecksum;
use std::path::Path;

const MAGIC: &[u8; 8] = b"FFIDX003";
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

impl QueryEngine {
    /// The caller supplies the canonical single-root configuration, including rules.
    #[must_use]
    pub fn encode_folder(&self, id: &str, config: &str) -> Option<Vec<u8>> {
        let mut parts = self
            .partitions
            .iter()
            .filter(|part| part.folder_id() == Some(id));
        let part = parts.next()?;
        let rows = &part.rows;
        if parts.next().is_some() || !part.hidden.is_empty() || !rows.aliases.is_empty() {
            return None;
        }
        // Each value below is at least as large in memory.
        if rows.bytes() > MAX_FOLDER_SNAPSHOT_BYTES {
            return None;
        }
        let mut bytes = Vec::from(*MAGIC);
        put_text(&mut bytes, config)?;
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
    ) -> Option<Self> {
        if bytes.len() > MAX_FOLDER_SNAPSHOT_BYTES
            || self.partitions.iter().any(|p| p.folder_id() == Some(id))
        {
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
        let budget = self.available_budget(id);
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
        if count == 0 || count > max_entries || rows.bytes() + count * 45 > budget {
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
        let mut partition = Partition::build(folder_rows);
        partition.provisional = true;
        let mut partitions = self.partitions.clone();
        partitions.push(Arc::new(partition));
        Some(Self {
            generation,
            partitions,
        })
    }
}
