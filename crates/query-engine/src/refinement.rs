//! Recheck a complete, bounded set of row numbers when a word grows.
use super::*;

/// At most 256 KiB of row numbers per partition. A partial set is unusable.
pub(super) const MAX_MATCHES: usize = 65_536;
const MAX_WORD_BYTES: usize = 128;

#[derive(Debug)]
pub(super) struct Candidates {
    pub generation: SnapshotGeneration,
    pub word: Box<str>,
    pub matches: Box<[u32]>,
}

/// Include the largest retained allocation in the index budget before a
/// search runs. Small partitions are cheaper to scan again.
pub(super) fn reserved_bytes(rows: usize) -> usize {
    if rows < 512 {
        return 0;
    }
    rows.min(MAX_MATCHES) * size_of::<u32>()
        + MAX_WORD_BYTES
        + size_of::<Candidates>()
        + 2 * size_of::<usize>()
}

/// Only sorted requests visit every matching row. Slash-free normalized
/// words match within one name, folder component or alias.
pub(super) fn eligible_word(predicates: &[QueryPredicate], page: PageRequest) -> Option<&str> {
    let [QueryPredicate::Literal(word)] = predicates else {
        return None;
    };
    (page.sort.is_some() && (1..=MAX_WORD_BYTES).contains(&word.len()) && !word.contains('/'))
        .then_some(word)
}

impl Partition {
    pub(super) fn narrowing(
        &self,
        generation: SnapshotGeneration,
        word: &str,
    ) -> Option<Arc<Candidates>> {
        let previous = self.refinement.lock().unwrap_or_else(|e| e.into_inner());
        let previous = previous.as_ref()?;
        (generation == previous.generation
            && word.len() > previous.word.len()
            && word.starts_with(&*previous.word))
        .then(|| Arc::clone(previous))
    }
}

impl Rows {
    /// For a small candidate set, avoid building a lookup for every name.
    pub(super) fn contains_word(&self, row: u32, word: &str) -> bool {
        let contains = |name| self.names.folded(name).contains(word);
        if contains(self.row_names[row as usize])
            || (!self.aliases.is_empty() && contains(self.display_name(row)))
        {
            return true;
        }
        let mut folder = self.folders[row as usize] as usize;
        while folder > 0 {
            if contains(self.folder_names[folder]) {
                return true;
            }
            folder = self.folder_parents[folder] as usize;
        }
        false
    }
}
