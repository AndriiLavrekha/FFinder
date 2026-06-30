//! Foundational model types shared by FFinder crates.
//!
//! This crate intentionally contains no Windows API calls. Platform-specific
//! crates convert raw filesystem records into these project-owned types.

/// Dense internal identifier for an indexed item row.
///
/// `ItemId` is not a stable external identity and must not be serialized as a
/// durable file identity across snapshots.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ItemId(u64);

impl ItemId {
    #[must_use]
    pub const fn new(value: u64) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// Dense internal identifier for a known volume row.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct VolumeId(u32);

impl VolumeId {
    #[must_use]
    pub const fn new(value: u32) -> Self {
        Self(value)
    }

    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Stable filesystem identity within a volume.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum FileKey {
    Ntfs64(u64),
    Refs128(u128),
    FileId128([u8; 16]),
}

/// Project-owned volume identity.
#[derive(Clone, Debug, Eq, Hash, PartialEq)]
pub struct VolumeKey {
    value: String,
}

impl VolumeKey {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.value
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn item_id_roundtrips_raw_value() {
        let id = ItemId::new(42);
        assert_eq!(id.get(), 42);
    }

    #[test]
    fn volume_id_roundtrips_raw_value() {
        let id = VolumeId::new(7);
        assert_eq!(id.get(), 7);
    }

    #[test]
    fn file_key_supports_ntfs_and_refs_shapes() {
        assert_eq!(FileKey::Ntfs64(5), FileKey::Ntfs64(5));
        assert_eq!(FileKey::Refs128(9), FileKey::Refs128(9));
        assert_eq!(
            FileKey::FileId128([0xAB; 16]),
            FileKey::FileId128([0xAB; 16])
        );
    }

    #[test]
    fn volume_key_exposes_borrowed_value() {
        let key = VolumeKey::new("volume-guid");
        assert_eq!(key.as_str(), "volume-guid");
    }
}
