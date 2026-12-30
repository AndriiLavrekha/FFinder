//! Pure safe FIPS 180-4 SHA-256 and versioned optional external provider
//! approval store (`FFPRV\0\x01`, ADR 0017).
//!
//! Installing FFinder never creates or enables any provider record. Corrupt or
//! future-version records fail closed without overwriting the file on disk.

use crate::collections::FileStamp;

pub const PROVIDERS_MAGIC: &[u8; 7] = b"FFPRV\0\x01";
pub const MAX_PROVIDERS_BYTES: usize = 256 * 1024;
pub const MAX_PROVIDER_RECORDS: usize = 32;

const K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// Streaming FIPS 180-4 SHA-256 hasher (zero unsafe code, zero extra crates).
#[derive(Clone, Debug)]
pub struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    buf_len: usize,
    total_len: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    #[must_use]
    pub fn new() -> Self {
        Self {
            state: [
                0x6a09_e667,
                0xbb67_ae85,
                0x3c6e_f372,
                0xa54f_f53a,
                0x510e_527f,
                0x9b05_688c,
                0x1f83_d9ab,
                0x5be0_cd19,
            ],
            buf: [0u8; 64],
            buf_len: 0,
            total_len: 0,
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total_len = self.total_len.wrapping_add(data.len() as u64);
        if self.buf_len > 0 {
            let take = data.len().min(64 - self.buf_len);
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    #[must_use]
    pub fn finalize(mut self) -> [u8; 32] {
        let bit_len = self.total_len.wrapping_mul(8);
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..64].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf_len = 0;
        }
        self.buf[self.buf_len..56].fill(0);
        self.buf[56..64].copy_from_slice(&bit_len.to_be_bytes());
        let block = self.buf;
        self.compress(&block);
        let mut out = [0u8; 32];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                block[i * 4],
                block[i * 4 + 1],
                block[i * 4 + 2],
                block[i * 4 + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
}

/// Computes SHA-256 digest of a byte slice.
#[must_use]
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize()
}

/// Formats a 32-byte digest as lowercase hex.
#[must_use]
pub fn hex_digest(digest: &[u8; 32]) -> String {
    let mut out = String::with_capacity(64);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(out, "{b:02x}");
    }
    out
}

/// Closed set of optional external provider roles (ADR 0017).
#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Hash)]
pub enum ProviderRole {
    MediaConverter,
    ImageConverter,
    DiffViewer,
    ArchiveManager,
}

impl ProviderRole {
    #[must_use]
    pub fn as_code(self) -> u8 {
        match self {
            Self::MediaConverter => 1,
            Self::ImageConverter => 2,
            Self::DiffViewer => 3,
            Self::ArchiveManager => 4,
        }
    }

    #[must_use]
    pub fn from_code(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::MediaConverter),
            2 => Some(Self::ImageConverter),
            3 => Some(Self::DiffViewer),
            4 => Some(Self::ArchiveManager),
            _ => None,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::MediaConverter => "Audio/Video converter",
            Self::ImageConverter => "Image converter",
            Self::DiffViewer => "Comparison viewer",
            Self::ArchiveManager => "Archive manager",
        }
    }
}

/// User-approved pinned external executable record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProviderApproval {
    pub role: ProviderRole,
    pub path: String,
    pub sha256: [u8; 32],
    pub stamp: FileStamp,
    pub version: String,
    pub enabled: bool,
}

/// Versioned local approval store (`FFPRV\0\x01`).
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct ProviderStore {
    pub revision: u64,
    pub records: Vec<ProviderApproval>,
}

fn push_str(out: &mut Vec<u8>, s: &str) -> Result<(), String> {
    if s.len() > 1024 {
        return Err("Provider field exceeds length limit.".into());
    }
    out.extend_from_slice(&(s.len() as u32).to_le_bytes());
    out.extend_from_slice(s.as_bytes());
    Ok(())
}

fn take_str(cur: &mut &[u8], max_len: usize) -> Result<String, String> {
    let (b, rest) = cur
        .split_at_checked(4)
        .ok_or("Truncated provider record.")?;
    let len = u32::from_le_bytes(b.try_into().unwrap()) as usize;
    if len > max_len {
        return Err("Provider field exceeds safety limit.".into());
    }
    let (raw, rest) = rest
        .split_at_checked(len)
        .ok_or("Truncated provider field.")?;
    *cur = rest;
    let s = std::str::from_utf8(raw).map_err(|_| "Invalid UTF-8 in provider store.")?;
    if s.chars().any(char::is_control) {
        return Err("Control character rejected in provider store.".into());
    }
    Ok(s.to_owned())
}

fn take_u64(cur: &mut &[u8]) -> Result<u64, String> {
    let (b, rest) = cur
        .split_at_checked(8)
        .ok_or("Truncated provider integer.")?;
    *cur = rest;
    Ok(u64::from_le_bytes(b.try_into().unwrap()))
}

impl ProviderStore {
    pub fn encode(&self) -> Result<Vec<u8>, String> {
        if self.records.len() > MAX_PROVIDER_RECORDS {
            return Err("Too many provider records.".into());
        }
        let mut out = Vec::new();
        out.extend_from_slice(PROVIDERS_MAGIC);
        out.extend_from_slice(&self.revision.to_le_bytes());
        out.extend_from_slice(&(self.records.len() as u32).to_le_bytes());
        for r in &self.records {
            out.push(r.role.as_code());
            out.push(u8::from(r.enabled));
            push_str(&mut out, &r.path)?;
            out.extend_from_slice(&r.sha256);
            out.extend_from_slice(&r.stamp.volume.to_le_bytes());
            out.extend_from_slice(&r.stamp.id);
            out.extend_from_slice(&r.stamp.created.to_le_bytes());
            out.extend_from_slice(&r.stamp.modified.to_le_bytes());
            out.extend_from_slice(&r.stamp.size.to_le_bytes());
            out.push(u8::from(r.stamp.directory));
            push_str(&mut out, &r.version)?;
        }
        if out.len() > MAX_PROVIDERS_BYTES {
            return Err("Provider store exceeds 256 KiB limit.".into());
        }
        Ok(out)
    }

    /// Strictly decodes `FFPRV\0\x01`; fails closed on corrupt, truncated, or
    /// future-version payloads without implying any approval.
    pub fn decode(bytes: &[u8]) -> Result<Self, String> {
        if bytes.len() > MAX_PROVIDERS_BYTES {
            return Err("Provider store exceeds 256 KiB limit.".into());
        }
        let Some(mut cur) = bytes.strip_prefix(PROVIDERS_MAGIC) else {
            return Err("Unsupported or corrupt provider store header.".into());
        };
        let revision = take_u64(&mut cur)?;
        let (cnt_b, rest) = cur.split_at_checked(4).ok_or("Truncated provider count.")?;
        cur = rest;
        let count = u32::from_le_bytes(cnt_b.try_into().unwrap()) as usize;
        if count > MAX_PROVIDER_RECORDS {
            return Err("Provider count exceeds limit.".into());
        }
        let mut records = Vec::with_capacity(count);
        let mut seen_roles = [false; 4];
        for _ in 0..count {
            let (&role_b, rest) = cur.split_first().ok_or("Truncated provider role.")?;
            let (&enabled_b, rest) = rest.split_first().ok_or("Truncated provider flag.")?;
            cur = rest;
            let role = ProviderRole::from_code(role_b).ok_or("Unknown provider role.")?;
            if seen_roles[role_b as usize - 1] {
                return Err("Duplicate provider role in store.".into());
            }
            seen_roles[role_b as usize - 1] = true;
            if enabled_b > 1 {
                return Err("Invalid provider enabled flag.".into());
            }
            let path = take_str(&mut cur, 1024)?;
            let (sha_b, rest) = cur
                .split_at_checked(32)
                .ok_or("Truncated provider digest.")?;
            cur = rest;
            let sha256: [u8; 32] = sha_b.try_into().unwrap();
            let volume = take_u64(&mut cur)?;
            let (id_b, rest) = cur
                .split_at_checked(16)
                .ok_or("Truncated provider file ID.")?;
            cur = rest;
            let id: [u8; 16] = id_b.try_into().unwrap();
            let created = take_u64(&mut cur)?;
            let modified = take_u64(&mut cur)?;
            let size = take_u64(&mut cur)?;
            let (&dir_b, rest) = cur.split_first().ok_or("Truncated provider dir flag.")?;
            cur = rest;
            if dir_b > 1 {
                return Err("Invalid provider directory flag.".into());
            }
            let version = take_str(&mut cur, 128)?;
            records.push(ProviderApproval {
                role,
                path,
                sha256,
                stamp: FileStamp {
                    volume,
                    id,
                    created,
                    modified,
                    size,
                    directory: dir_b == 1,
                },
                version,
                enabled: enabled_b == 1,
            });
        }
        if !cur.is_empty() {
            return Err("Unexpected trailing bytes in provider store.".into());
        }
        Ok(Self { revision, records })
    }

    /// Finds the active enabled approval for `role`, if any.
    #[must_use]
    pub fn active(&self, role: ProviderRole) -> Option<&ProviderApproval> {
        self.records.iter().find(|r| r.role == role && r.enabled)
    }

    /// Revokes all records for `role` and advances `revision`.
    pub fn revoke(&mut self, role: ProviderRole) {
        let before = self.records.len();
        self.records.retain(|r| r.role != role);
        if self.records.len() != before {
            self.revision = self.revision.saturating_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_fips_180_4_vectors() {
        // Empty message.
        assert_eq!(
            hex_digest(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        // "abc".
        assert_eq!(
            hex_digest(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        // 448-bit message.
        assert_eq!(
            hex_digest(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // 896-bit message.
        assert_eq!(
            hex_digest(&sha256(
                b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"
            )),
            "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
        );
        // Multi-chunk streaming produces identical digest.
        let mut h = Sha256::new();
        h.update(b"ab");
        h.update(b"c");
        assert_eq!(h.finalize(), sha256(b"abc"));
    }

    #[test]
    fn provider_store_round_trips_and_rejects_corrupt_or_future() {
        let store = ProviderStore {
            revision: 7,
            records: vec![ProviderApproval {
                role: ProviderRole::MediaConverter,
                path: r"C:\Tools\ffmpeg.exe".into(),
                sha256: sha256(b"binary"),
                stamp: FileStamp {
                    volume: 1,
                    id: [2; 16],
                    created: 3,
                    modified: 4,
                    size: 5,
                    directory: false,
                },
                version: "7.1".into(),
                enabled: true,
            }],
        };
        let enc = store.encode().unwrap();
        let dec = ProviderStore::decode(&enc).unwrap();
        assert_eq!(dec, store);
        assert!(dec.active(ProviderRole::MediaConverter).is_some());

        // Future version rejected fail-closed.
        let mut future = enc.clone();
        future[6] = 2;
        assert!(ProviderStore::decode(&future).is_err());

        // Truncated/corrupt rejected fail-closed.
        assert!(ProviderStore::decode(&enc[..10]).is_err());
        let mut extra = enc;
        extra.push(0);
        assert!(ProviderStore::decode(&extra).is_err());
    }
}
