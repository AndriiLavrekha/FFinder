//! Total size of all indexed files inside each folder.
use super::*;

const NONE: u32 = u32::MAX;

#[derive(Clone, Debug, Default)]
pub(super) struct FolderSizes {
    /// Every folder row in order, with its place in the folder tree. Folders
    /// without indexed contents get places after the end of the tree.
    places: Arc<Vec<(u32, u32)>>,
    /// By place.
    totals: Vec<u64>,
}

fn name(rows: &Rows, name: u32) -> &str {
    rows.names.original(name).trim_end_matches(['/', '\\'])
}

/// The parent and name of every folder in the tree.
fn tree(rows: &Rows) -> impl Iterator<Item = ((u32, &str), u32)> {
    (1..rows.folder_parents.len()).map(|at| {
        let name = name(rows, rows.folder_names[at]);
        ((rows.folder_parents[at], name), at as u32)
    })
}

impl FolderSizes {
    pub(super) fn new(rows: &Rows) -> Self {
        let tree: HashMap<_, _> = tree(rows).collect();
        let mut end = rows.folder_parents.len() as u32;
        let places = (0..rows.len())
            .filter(|row| rows.kinds[*row] == ItemKind::Directory)
            .map(|row| {
                let key = (rows.folders[row], name(rows, rows.row_names[row]));
                let place = tree.get(&key).copied().unwrap_or_else(|| {
                    end += 1;
                    end - 1
                });
                (row as u32, place)
            })
            .collect();
        Self {
            places: Arc::new(places),
            totals: vec![0; end as usize],
        }
        .counted(rows, 0..rows.len() as u32)
    }

    /// The same folders, but only `visible` files count.
    pub(super) fn counted(&self, rows: &Rows, visible: impl Iterator<Item = u32>) -> Self {
        let mut totals = vec![0_u64; self.totals.len()];
        for row in visible {
            let row = row as usize;
            if rows.kinds[row] == ItemKind::File {
                let total = &mut totals[rows.folders[row] as usize];
                *total = total.saturating_add(rows.sizes[row]);
            }
        }
        // Every folder comes after its parent.
        for folder in (1..rows.folder_parents.len()).rev() {
            let parent = rows.folder_parents[folder] as usize;
            totals[parent] = totals[parent].saturating_add(totals[folder]);
        }
        Self {
            places: Arc::clone(&self.places),
            totals,
        }
    }

    /// Folder rows without a place in the tree, with their parent and name.
    fn childless<'a>(&'a self, rows: &'a Rows) -> impl Iterator<Item = ((u32, &'a str), u32)> {
        let end = rows.folder_parents.len() as u32;
        let childless = self.places.iter().filter(move |(_, place)| *place >= end);
        childless.map(|(row, place)| {
            let row = *row as usize;
            let key = (rows.folders[row], name(rows, rows.row_names[row]));
            (key, *place)
        })
    }

    /// Adds up the sizes of folders that are known to both partitions of one
    /// root. `other` is the small one.
    pub(super) fn join(&mut self, rows: &Rows, other: &mut Self, other_rows: &Rows) {
        let places: HashMap<_, _> = tree(other_rows)
            .chain(other.childless(other_rows))
            .collect();
        let mut pairs = Vec::new();
        let mut found = vec![0; rows.folder_parents.len()];
        for ((parent, name), place) in tree(rows).chain(self.childless(rows)) {
            let same = match found[parent as usize] {
                NONE => None,
                parent => places.get(&(parent, name)),
            };
            if let Some(&same) = same {
                pairs.push((place as usize, same as usize));
            }
            if let Some(found) = found.get_mut(place as usize) {
                *found = same.copied().unwrap_or(NONE);
            }
        }
        for (a, b) in pairs {
            let total = self.totals[a].saturating_add(other.totals[b]);
            self.totals[a] = total;
            other.totals[b] = total;
        }
    }

    pub(super) fn of(&self, row: u32) -> u64 {
        self.places
            .binary_search_by_key(&row, |(row, _)| *row)
            .ok()
            .and_then(|at| self.totals.get(self.places[at].1 as usize))
            .copied()
            .unwrap_or(0)
    }
}

impl Partition {
    /// The size that is shown for a row. A folder has the size of its files.
    pub(super) fn size(&self, row: u32) -> u64 {
        match self.rows.kinds[row as usize] {
            ItemKind::Directory => self.folder_sizes.of(row),
            _ => self.rows.sizes[row as usize],
        }
    }

    pub(super) fn result_row(&self, row: u32) -> SearchResultRow {
        let mut result = self.rows.result_row(row);
        if let Some(metadata) = &mut result.metadata {
            metadata.size_bytes = self.size(row);
        }
        result
    }
}
