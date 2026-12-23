//! Disposable, versioned search partitions. Only a complete decode can be
//! published. Every count is bounded before allocation and every posting
//! must address a row in this partition. The checksum detects corruption.
use super::*;
use ffinder_core_model::SegmentPayloadChecksum;
use std::path::{Component, Path};

const MAGIC: &[u8; 8] = b"FFIDX002";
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
    fn postings(&mut self, rows: usize, budget: &mut usize) -> Option<HashMap<String, Vec<u32>>> {
        let count = self.u32()? as usize;
        if count > self.0.len() / 13 {
            return None;
        }
        let mut map = HashMap::new();
        for _ in 0..count {
            let key = self.text()?;
            let len = self.u32()? as usize;
            if key.is_empty() || len == 0 || len > rows || len > self.0.len() / 4 {
                return None;
            }
            *budget = budget.checked_sub(key.len() + 128 + len * 4)?;
            let mut list = Vec::with_capacity(len);
            for _ in 0..len {
                let value = self.u32()?;
                if value as usize >= rows || list.last().is_some_and(|last| *last >= value) {
                    return None;
                }
                list.push(value);
            }
            if map.insert(key.to_owned(), list).is_some() {
                return None;
            }
        }
        Some(map)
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
        if parts.next().is_some() || !part.hidden.is_empty() {
            return None;
        }
        let mut bytes = Vec::from(*MAGIC);
        put_text(&mut bytes, config)?;
        put_u32(&mut bytes, part.rows.documents.len())?;
        for document in &part.rows.documents {
            if bytes.len() > MAX_FOLDER_SNAPSHOT_BYTES {
                return None;
            }
            put_text(&mut bytes, &document.path)?;
            bytes.extend_from_slice(&document.item_id.get().to_le_bytes());
            bytes.push(match document.kind {
                ItemKind::File => 1,
                ItemKind::Directory => 2,
                ItemKind::Other => 3,
            });
            bytes.extend_from_slice(&document.size_bytes.to_le_bytes());
            bytes.extend_from_slice(&document.modified_yyyymmdd.to_le_bytes());
            bytes.extend_from_slice(&document.times.modified.to_le_bytes());
            bytes.extend_from_slice(&document.times.created.to_le_bytes());
        }
        for index in [&part.rows.trigram_index, &part.rows.extension_index] {
            put_u32(&mut bytes, index.len())?;
            for (key, values) in index {
                put_text(&mut bytes, key)?;
                put_u32(&mut bytes, values.len())?;
                if values.len() > (MAX_FOLDER_SNAPSHOT_BYTES.saturating_sub(bytes.len())) / 4 {
                    return None;
                }
                for value in values {
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
            }
        }
        let checksum = SegmentPayloadChecksum::from_bytes(&bytes);
        bytes.extend_from_slice(&checksum.get().to_le_bytes());
        (bytes.len() <= MAX_FOLDER_SNAPSHOT_BYTES).then_some(bytes)
    }

    /// Restore a configured root into a new snapshot without walking the
    /// filesystem or regenerating the posting lists. Existing roots win.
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
        let count = data.u32()? as usize;
        if count == 0 || count > max_entries || count > data.0.len() / 33 {
            return None;
        }
        let mut budget = self.available_budget(id);
        let initial = budget;
        if count > budget / std::mem::size_of::<SearchDocument>() {
            return None;
        }
        let source = Arc::new(SearchResultSource::folder_root(id));
        let mut documents = Vec::with_capacity(count);
        for _ in 0..count {
            let path = data.text()?;
            let relative = Path::new(path).strip_prefix(root).ok()?;
            if path.contains('\0')
                || relative
                    .components()
                    .any(|part| !matches!(part, Component::Normal(_)))
            {
                return None;
            }
            let name = relative.file_name()?.to_str()?;
            let item_id = ItemId::new(data.u64()?);
            let kind = match data.take(1)?[0] {
                1 => ItemKind::File,
                2 => ItemKind::Directory,
                3 => ItemKind::Other,
                _ => return None,
            };
            let document = SearchDocument::new_with_source(
                item_id,
                path,
                name,
                kind,
                data.u64()?,
                data.u32()?,
                Arc::clone(&source),
            )
            .with_times(FileTimes {
                modified: data.u32()?,
                created: data.u32()?,
            });
            budget = budget.checked_sub(document.index_cost())?;
            documents.push(document);
        }
        // Bound map allocation separately from the retained document estimate.
        let mut decode_budget =
            initial.checked_sub(count * std::mem::size_of::<SearchDocument>())?;
        let trigram_index = data.postings(count, &mut decode_budget)?;
        let extension_index = data.postings(count, &mut decode_budget)?;
        if !data.0.is_empty() {
            return None;
        }
        let estimated_bytes =
            Partition::retained_bytes(&documents, &trigram_index, &extension_index);
        if estimated_bytes > initial {
            return None;
        }
        let mut partitions = self.partitions.clone();
        partitions.push(Arc::new(Partition {
            estimated_bytes,
            provisional: true,
            files: Partition::file_order(&documents),
            hidden: Vec::new(),
            sorted: Mutex::default(),
            rows: Arc::new(PartitionRows {
                documents,
                trigram_index,
                extension_index,
            }),
        }));
        Some(Self {
            generation,
            partitions,
        })
    }
}
