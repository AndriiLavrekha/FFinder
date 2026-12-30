//! Strict single-disk ZIP/JAR parser and streaming integrity verifier (ADR 0016).
//!
//! Runs identically inside the B3 Low-IL restricted worker over the bounded
//! pipe read-range protocol and inside unit tests over in-memory buffers.
//! Never interprets member names as filesystem paths and never writes files
//! during inspection or integrity testing.

use ffinder_gui::{ArchiveIntegrityReport, ArchiveListing, ArchiveMember, IntegrityStatus};
use std::io::{self, Read};

pub const MAX_ZIP_ENTRIES: usize = 4_096;
pub const MAX_CD_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_RAW_ARCHIVE_BYTES: u64 = u32::MAX as u64; // strictly < 4 GiB
pub const MAX_JOB_RAW_BYTES: u64 = 8 * 1024 * 1024 * 1024; // 8 GiB
pub const MAX_JOB_EXPANDED_BYTES: u64 = 4 * 1024 * 1024 * 1024; // 4 GiB
pub const MAX_READ_CHUNK: usize = 256 * 1024;
pub const MAX_MEMBER_NAME_BYTES: usize = 1024;
const MAX_EOCD_SCAN: u64 = 65_535 + 22;
const FLAG_ENCRYPTED: u16 = 0x0001;
const FLAG_DATA_DESCRIPTOR: u16 = 0x0008;
const FLAG_STRONG_ENC: u16 = 0x0040;
const FLAG_UTF8: u16 = 0x0800;

/// Bounded random-access reader over a verified archive handle (or test slice).
pub trait ReadRange {
    fn len(&self) -> u64;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn read_at(&mut self, offset: u64, len: usize) -> Result<Vec<u8>, String>;
    fn raw_bytes_read(&self) -> u64;
    fn notify_member_start(&mut self) {}
}

/// In-memory range reader for unit tests and pure validation checks.
pub struct SliceReader<'a> {
    data: &'a [u8],
    raw_read: u64,
}

impl<'a> SliceReader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, raw_read: 0 }
    }
}

impl ReadRange for SliceReader<'_> {
    fn len(&self) -> u64 {
        self.data.len() as u64
    }

    fn read_at(&mut self, offset: u64, len: usize) -> Result<Vec<u8>, String> {
        if len > MAX_READ_CHUNK {
            return Err("Read request exceeds chunk limit.".into());
        }
        let end = offset
            .checked_add(len as u64)
            .ok_or("Archive offset overflow.")?;
        if end > self.data.len() as u64 {
            return Err("Archive read exceeds file size.".into());
        }
        self.raw_read = self.raw_read.saturating_add(len as u64);
        if self.raw_read > MAX_JOB_RAW_BYTES {
            return Err("Raw archive read budget exceeded.".into());
        }
        Ok(self.data[offset as usize..end as usize].to_vec())
    }

    fn raw_bytes_read(&self) -> u64 {
        self.raw_read
    }
}

fn read_exact_range(
    reader: &mut impl ReadRange,
    offset: u64,
    len: usize,
) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(len);
    let mut cur = offset;
    let mut rem = len;
    while rem > 0 {
        let take = rem.min(MAX_READ_CHUNK);
        let chunk = reader.read_at(cur, take)?;
        if chunk.len() != take {
            return Err("Short archive read.".into());
        }
        out.extend_from_slice(&chunk);
        cur = cur
            .checked_add(take as u64)
            .ok_or("Archive offset overflow.")?;
        rem -= take;
    }
    Ok(out)
}

fn u16_le(buf: &[u8], off: usize) -> Result<u16, String> {
    let b: [u8; 2] = buf
        .get(off..off + 2)
        .and_then(|s| s.try_into().ok())
        .ok_or("Truncated archive header.")?;
    Ok(u16::from_le_bytes(b))
}

fn u32_le(buf: &[u8], off: usize) -> Result<u32, String> {
    let b: [u8; 4] = buf
        .get(off..off + 4)
        .and_then(|s| s.try_into().ok())
        .ok_or("Truncated archive header.")?;
    Ok(u32::from_le_bytes(b))
}

#[derive(Clone, Debug)]
pub struct ParsedEntry {
    pub ordinal: u32,
    pub raw_name: Vec<u8>,
    pub name: String,
    pub flags: u16,
    pub method: u16,
    pub crc32: u32,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub local_header_offset: u64,
    pub data_offset: u64,
    pub data_end: u64,
    pub descriptor_end: u64,
    pub is_dir: bool,
    pub is_symlink_or_special: bool,
    pub unsupported_reason: Option<String>,
}

#[derive(Clone, Debug)]
pub struct ParsedArchive {
    pub read_only: bool,
    pub cd_offset: u64,
    pub entries: Vec<ParsedEntry>,
    pub warnings: Vec<String>,
}

impl ParsedArchive {
    pub fn to_listing(&self) -> ArchiveListing {
        let members = self
            .entries
            .iter()
            .map(|e| ArchiveMember {
                ordinal: e.ordinal,
                name: e.name.clone(),
                compressed_size: e.compressed_size,
                uncompressed_size: e.uncompressed_size,
                crc32: e.crc32,
                method: e.method,
                is_dir: e.is_dir,
                is_symlink_or_special: e.is_symlink_or_special,
                unsupported_reason: e.unsupported_reason.clone(),
            })
            .collect();
        ArchiveListing {
            read_only: self.read_only,
            entry_count: self.entries.len(),
            members,
            warnings: self.warnings.clone(),
            complete: true,
        }
    }
}

fn is_symlink_or_special_attrs(version_made_by: u16, external_attrs: u32) -> bool {
    let made_os = version_made_by >> 8;
    // Flag POSIX special/symlink file modes for Unix-family producers (Linux 3,
    // macOS/Darwin 19, BSD, etc. — anything other than DOS/OS2/NTFS/VFAT).
    if !matches!(made_os, 0 | 6 | 10 | 14) {
        let mode = (external_attrs >> 16) & 0o170_000;
        if mode != 0 && mode != 0o100_000 && mode != 0o040_000 {
            return true;
        }
    }
    // Windows FILE_ATTRIBUTE_REPARSE_POINT (0x400) or DEVICE (0x40).
    if matches!(made_os, 0 | 6 | 10 | 14) && (external_attrs & 0x440) != 0 {
        return true;
    }
    false
}

fn decode_member_name(raw: &[u8], flags: u16) -> Result<String, String> {
    if raw.is_empty() || raw.len() > MAX_MEMBER_NAME_BYTES {
        return Err("Archive member name length is outside safe bounds.".into());
    }
    if (flags & FLAG_UTF8) != 0 || raw.is_ascii() {
        std::str::from_utf8(raw)
            .map(str::to_owned)
            .map_err(|_| "Archive member name is not valid UTF-8.".into())
    } else {
        Err("Archive member name uses ambiguous non-UTF-8 encoding.".into())
    }
}

/// Strictly parses a single-disk ZIP/JAR container, verifying EOCD, central
/// directory bounds, local-vs-central header agreement, and non-overlapping
/// data ranges. Preserves exact ordinal `0..count` including duplicate names.
pub fn parse_zip(reader: &mut impl ReadRange, read_only: bool) -> Result<ParsedArchive, String> {
    let file_len = reader.len();
    if file_len < 22 {
        return Err("File is too small to be a valid ZIP archive.".into());
    }
    if file_len >= MAX_RAW_ARCHIVE_BYTES {
        return Err("ZIP archives 4 GiB or larger (ZIP64) are unsupported.".into());
    }
    let scan_len = file_len.min(MAX_EOCD_SCAN + 20) as usize;
    let scan_start = file_len - scan_len as u64;
    let tail = read_exact_range(reader, scan_start, scan_len)?;
    let Some(rel) = tail.windows(4).rposition(|w| w == b"PK\x05\x06") else {
        return Err("Missing ZIP end-of-central-directory record.".into());
    };
    let eocd = tail
        .get(rel..rel + 22)
        .ok_or("Truncated ZIP end-of-central-directory record.")?;
    let eocd_off = scan_start + rel as u64;
    let comment_len = u16_le(eocd, 20)? as u64;
    if eocd_off + 22 + comment_len != file_len {
        return Err("Trailing bytes after ZIP end-of-central-directory are unsupported.".into());
    }
    if rel >= 20 && tail.get(rel - 20..rel - 16) == Some(b"PK\x06\x07") {
        return Err("ZIP64 archives are unsupported.".into());
    }
    let disk = u16_le(eocd, 4)?;
    let cd_disk = u16_le(eocd, 6)?;
    let entries_disk = u16_le(eocd, 8)?;
    let entries_total = u16_le(eocd, 10)?;
    let cd_size = u32_le(eocd, 12)?;
    let cd_offset = u32_le(eocd, 16)?;
    if disk != 0 || cd_disk != 0 || entries_disk != entries_total {
        return Err("Split or multi-disk ZIP archives are unsupported.".into());
    }
    if entries_total == u16::MAX || cd_size == u32::MAX || cd_offset == u32::MAX {
        return Err("ZIP64 archives are unsupported.".into());
    }
    let count = usize::from(entries_total);
    if count > MAX_ZIP_ENTRIES {
        return Err("Archive exceeds the 4,096-entry limit.".into());
    }
    if cd_size as usize > MAX_CD_BYTES {
        return Err("Archive central directory exceeds the 16 MiB limit.".into());
    }
    let cd_end = u64::from(cd_offset)
        .checked_add(u64::from(cd_size))
        .ok_or("Central directory offset overflow.")?;
    if cd_end != eocd_off {
        return Err("Central directory bounds do not match archive trailer.".into());
    }
    let cd = read_exact_range(reader, u64::from(cd_offset), cd_size as usize)?;
    let mut pos = 0usize;
    let mut entries = Vec::with_capacity(count);
    let mut warnings = Vec::new();
    for ord in 0..count {
        if cd.get(pos..pos + 4) != Some(b"PK\x01\x02") {
            return Err("Invalid central directory entry signature.".into());
        }
        let version_made_by = u16_le(&cd, pos + 4)?;
        let flags = u16_le(&cd, pos + 8)?;
        let method = u16_le(&cd, pos + 10)?;
        let crc32 = u32_le(&cd, pos + 16)?;
        let comp_size = u32_le(&cd, pos + 20)?;
        let uncomp_size = u32_le(&cd, pos + 24)?;
        let name_len = usize::from(u16_le(&cd, pos + 28)?);
        let extra_len = usize::from(u16_le(&cd, pos + 30)?);
        let cmt_len = usize::from(u16_le(&cd, pos + 32)?);
        let disk_start = u16_le(&cd, pos + 34)?;
        let external_attrs = u32_le(&cd, pos + 38)?;
        let local_off = u32_le(&cd, pos + 42)?;
        if disk_start != 0
            || comp_size == u32::MAX
            || uncomp_size == u32::MAX
            || local_off == u32::MAX
        {
            return Err("Split or ZIP64 archive entries are unsupported.".into());
        }
        let rec_end = pos
            .checked_add(46)
            .and_then(|v| v.checked_add(name_len))
            .and_then(|v| v.checked_add(extra_len))
            .and_then(|v| v.checked_add(cmt_len))
            .ok_or("Central directory record overflows.")?;
        if rec_end > cd.len() {
            return Err("Truncated central directory record.".into());
        }
        let raw_name = cd[pos + 46..pos + 46 + name_len].to_vec();
        let extra = &cd[pos + 46 + name_len..pos + 46 + name_len + extra_len];
        if extra_contains_zip64(extra) {
            return Err("ZIP64 extra field is unsupported.".into());
        }
        pos = rec_end;

        let name = decode_member_name(&raw_name, flags)?;
        let is_symlink_or_special = is_symlink_or_special_attrs(version_made_by, external_attrs);
        let is_dir = name.ends_with('/') && !is_symlink_or_special;
        if is_dir && (uncomp_size != 0 || comp_size != 0) {
            return Err("Directory record carries unexpected payload bytes.".into());
        }
        if is_dir && name.ends_with("//") {
            return Err("Directory record has repeated trailing slashes.".into());
        }
        let mut unsupported_reason = None;
        if (flags & (FLAG_ENCRYPTED | FLAG_STRONG_ENC)) != 0 {
            unsupported_reason = Some("Encrypted member is unsupported.".into());
        } else if !matches!(method, 0 | 8) {
            unsupported_reason = Some("Compression method is unsupported.".into());
        } else if is_symlink_or_special {
            unsupported_reason = Some("Symbolic links and special entries are unsupported.".into());
        }
        let local_header_offset = u64::from(local_off);
        let lh = read_exact_range(reader, local_header_offset, 30)?;
        if lh.get(0..4) != Some(b"PK\x03\x04") {
            return Err("Invalid local file header signature.".into());
        }
        let lh_flags = u16_le(&lh, 6)?;
        let lh_method = u16_le(&lh, 8)?;
        let lh_crc = u32_le(&lh, 14)?;
        let lh_comp = u32_le(&lh, 18)?;
        let lh_uncomp = u32_le(&lh, 22)?;
        let lh_name_len = usize::from(u16_le(&lh, 26)?);
        let lh_extra_len = usize::from(u16_le(&lh, 28)?);
        if lh_flags != flags || lh_method != method || lh_name_len != name_len {
            return Err("Local and central headers disagree on member metadata.".into());
        }
        let lh_name = read_exact_range(reader, local_header_offset + 30, lh_name_len)?;
        if lh_name != raw_name {
            return Err("Local and central headers disagree on member name.".into());
        }
        if (flags & FLAG_DATA_DESCRIPTOR) == 0
            && (lh_crc != crc32 || lh_comp != comp_size || lh_uncomp != uncomp_size)
        {
            return Err("Local and central headers disagree on member sizes or CRC32.".into());
        }
        if lh_extra_len > 0 {
            let lh_extra = read_exact_range(
                reader,
                local_header_offset + 30 + lh_name_len as u64,
                lh_extra_len,
            )?;
            if extra_contains_zip64(&lh_extra) {
                return Err("ZIP64 extra field in local header is unsupported.".into());
            }
        }
        let data_offset = local_header_offset
            .checked_add(30)
            .and_then(|v| v.checked_add(lh_name_len as u64))
            .and_then(|v| v.checked_add(lh_extra_len as u64))
            .ok_or("Local member data offset overflow.")?;
        let data_end = data_offset
            .checked_add(u64::from(comp_size))
            .ok_or("Local member data end overflow.")?;
        let mut descriptor_end = data_end;
        if (flags & FLAG_DATA_DESCRIPTOR) != 0 {
            let rem = u64::from(cd_offset).saturating_sub(data_end);
            let dd_len = if rem >= 16 {
                let probe = read_exact_range(reader, data_end, 4)?;
                if probe == b"PK\x07\x08" { 16 } else { 12 }
            } else if rem >= 12 {
                12
            } else {
                return Err("Truncated ZIP data descriptor.".into());
            };
            let dd = read_exact_range(reader, data_end, dd_len)?;
            let base = if dd_len == 16 { 4 } else { 0 };
            let dd_crc = u32_le(&dd, base)?;
            let dd_comp = u32_le(&dd, base + 4)?;
            let dd_uncomp = u32_le(&dd, base + 8)?;
            if dd_crc != crc32 || dd_comp != comp_size || dd_uncomp != uncomp_size {
                return Err("Data descriptor disagrees with central directory.".into());
            }
            descriptor_end = data_end
                .checked_add(dd_len as u64)
                .ok_or("Descriptor end overflow.")?;
        }
        if descriptor_end > u64::from(cd_offset) {
            return Err("Archive member payload extends into central directory.".into());
        }
        entries.push(ParsedEntry {
            ordinal: ord as u32,
            raw_name,
            name,
            flags,
            method,
            crc32,
            compressed_size: u64::from(comp_size),
            uncompressed_size: u64::from(uncomp_size),
            local_header_offset,
            data_offset,
            data_end,
            descriptor_end,
            is_dir,
            is_symlink_or_special,
            unsupported_reason,
        });
    }
    if pos != cd.len() {
        return Err("Central directory has unexpected trailing bytes.".into());
    }
    // Verify strictly non-overlapping local member ranges.
    let mut ranges: Vec<(u64, u64)> = entries
        .iter()
        .map(|e| (e.local_header_offset, e.descriptor_end))
        .collect();
    ranges.sort_unstable();
    let mut prev_end = 0u64;
    for (start, end) in ranges {
        if start < prev_end {
            return Err("Archive members overlap; rejecting ambiguous container.".into());
        }
        prev_end = end;
    }
    if read_only {
        warnings.push("JAR archives are read-only in FFinder.".into());
    }
    Ok(ParsedArchive {
        read_only,
        cd_offset: u64::from(cd_offset),
        entries,
        warnings,
    })
}

fn extra_contains_zip64(extra: &[u8]) -> bool {
    let mut pos = 0usize;
    while pos + 4 <= extra.len() {
        let id = u16::from_le_bytes([extra[pos], extra[pos + 1]]);
        let sz = usize::from(u16::from_le_bytes([extra[pos + 2], extra[pos + 3]]));
        if id == 0x0001 {
            return true;
        }
        let Some(next) = pos.checked_add(4).and_then(|v| v.checked_add(sz)) else {
            return true;
        };
        if next > extra.len() {
            return true;
        }
        pos = next;
    }
    false
}

struct RangeIo<'a, R: ReadRange> {
    reader: &'a mut R,
    offset: u64,
    remaining: u64,
    buf: Vec<u8>,
    pos: usize,
}

impl<'a, R: ReadRange> RangeIo<'a, R> {
    fn new(reader: &'a mut R, start: u64, len: u64) -> Self {
        Self {
            reader,
            offset: start,
            remaining: len,
            buf: Vec::new(),
            pos: 0,
        }
    }
}

impl<R: ReadRange> Read for RangeIo<'_, R> {
    fn read(&mut self, dst: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.buf.len() {
            if self.remaining == 0 {
                return Ok(0);
            }
            let take = self.remaining.min(MAX_READ_CHUNK as u64) as usize;
            let chunk = self
                .reader
                .read_at(self.offset, take)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            if chunk.is_empty() {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "Unexpected end of archive member.",
                ));
            }
            self.offset += chunk.len() as u64;
            self.remaining -= chunk.len() as u64;
            self.buf = chunk;
            self.pos = 0;
        }
        let n = dst.len().min(self.buf.len() - self.pos);
        dst[..n].copy_from_slice(&self.buf[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

/// Streams a single verified member through Stored or Deflate decoding,
/// feeding every decoded byte to `sink` and checking `expanded_budget`,
/// exact uncompressed size, and CRC32.
pub fn stream_member<R: ReadRange>(
    reader: &mut R,
    entry: &ParsedEntry,
    expanded_budget: &mut u64,
    mut sink: impl FnMut(&[u8]) -> Result<(), String>,
) -> Result<u64, String> {
    if let Some(reason) = &entry.unsupported_reason {
        return Err(reason.clone());
    }
    reader.notify_member_start();
    if entry.is_dir {
        return Ok(0);
    }
    let io_src = RangeIo::new(reader, entry.data_offset, entry.compressed_size);
    let mut hasher = crc32fast::Hasher::new();
    let mut total = 0u64;
    let mut buf = [0u8; 64 * 1024];
    let mut decode = |mut src: Box<dyn Read + '_>| -> Result<(), String> {
        loop {
            let n = src.read(&mut buf).map_err(|e| {
                let msg = e.to_string();
                if msg.contains("budget") {
                    msg
                } else {
                    "Corrupt or truncated compressed member stream.".to_owned()
                }
            })?;
            if n == 0 {
                break;
            }
            let slice = &buf[..n];
            total = total
                .checked_add(n as u64)
                .ok_or("Expanded member size overflow.")?;
            if total > entry.uncompressed_size {
                return Err("Expanded member exceeds declared uncompressed size.".into());
            }
            if *expanded_budget < n as u64 {
                return Err("Expanded byte budget exceeded.".into());
            }
            *expanded_budget -= n as u64;
            hasher.update(slice);
            sink(slice)?;
        }
        Ok(())
    };
    match entry.method {
        0 => decode(Box::new(io_src))?,
        8 => decode(Box::new(flate2::read::DeflateDecoder::new(io_src)))?,
        _ => return Err("Unsupported compression method.".into()),
    }
    if total != entry.uncompressed_size {
        return Err("Uncompressed size does not match archive header.".into());
    }
    if hasher.finalize() != entry.crc32 {
        return Err("CRC32 checksum mismatch.".into());
    }
    Ok(total)
}

/// Streams requested ordinals (or all entries if `ordinals` is empty) to a
/// counting CRC32 sink without writing any files.
pub fn verify_zip(
    reader: &mut impl ReadRange,
    read_only: bool,
    ordinals: &[u32],
    expanded_budget_limit: u64,
) -> ArchiveIntegrityReport {
    let parsed = match parse_zip(reader, read_only) {
        Ok(p) => p,
        Err(detail) => {
            return ArchiveIntegrityReport {
                status: IntegrityStatus::Failed,
                verified_count: 0,
                failed_count: 1,
                incomplete_count: 0,
                expanded_bytes: 0,
                raw_bytes_read: reader.raw_bytes_read(),
                detail,
            };
        }
    };
    let targets: Vec<&ParsedEntry> = if ordinals.is_empty() {
        parsed.entries.iter().collect()
    } else {
        let mut list = Vec::with_capacity(ordinals.len());
        for &ord in ordinals {
            match parsed.entries.get(ord as usize) {
                Some(entry) => list.push(entry),
                None => {
                    return ArchiveIntegrityReport {
                        status: IntegrityStatus::Failed,
                        verified_count: 0,
                        failed_count: 1,
                        incomplete_count: 0,
                        expanded_bytes: 0,
                        raw_bytes_read: reader.raw_bytes_read(),
                        detail: "Requested archive member ordinal does not exist.".into(),
                    };
                }
            }
        }
        list
    };
    let mut budget = expanded_budget_limit.min(MAX_JOB_EXPANDED_BYTES);
    let initial_budget = budget;
    let mut verified_count = 0usize;
    let mut failed_count = 0usize;
    let mut incomplete_count = 0usize;
    let mut first_issue: Option<String> = None;
    for entry in targets {
        if entry.unsupported_reason.is_some() {
            incomplete_count += 1;
            if first_issue.is_none() {
                first_issue = entry.unsupported_reason.clone();
            }
            continue;
        }
        match stream_member(reader, entry, &mut budget, |_| Ok(())) {
            Ok(_) => verified_count += 1,
            Err(err) if err.contains("budget") => {
                incomplete_count += 1;
                if first_issue.is_none() {
                    first_issue = Some(err);
                }
                break;
            }
            Err(err) => {
                failed_count += 1;
                if first_issue.is_none() {
                    first_issue = Some(err);
                }
            }
        }
    }
    let status = if failed_count > 0 {
        IntegrityStatus::Failed
    } else if incomplete_count > 0 {
        IntegrityStatus::Incomplete
    } else {
        IntegrityStatus::Verified
    };
    let detail = first_issue.unwrap_or_else(|| {
        "All checked members matched declared sizes and CRC32 checksums. Note: unsigned checksums do not prove authenticity."
            .into()
    });
    ArchiveIntegrityReport {
        status,
        verified_count,
        failed_count,
        incomplete_count,
        expanded_bytes: initial_budget - budget,
        raw_bytes_read: reader.raw_bytes_read(),
        detail,
    }
}

/// Candidate member passed to host-owned write-plan validation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MemberSpec {
    pub ordinal: u32,
    pub name: String,
    pub is_dir: bool,
    pub is_symlink_or_special: bool,
    pub unsupported_reason: Option<String>,
}

/// Host-validated relative archive member path with separated directory parts.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ValidatedMember {
    pub ordinal: u32,
    pub components: Vec<String>,
    pub is_dir: bool,
}

const MAX_MEMBER_DEPTH: usize = 64;

/// Strictly validates every member name and implied directory across an entire
/// archive write/extract plan. Rejects the ENTIRE plan on any single violation.
pub fn validate_write_plan(members: &[MemberSpec]) -> Result<Vec<ValidatedMember>, String> {
    use std::collections::{BTreeMap, BTreeSet};
    if members.is_empty() {
        return Err("Select at least one archive member.".into());
    }
    if members.len() > MAX_ZIP_ENTRIES {
        return Err("Archive write plan exceeds the 4,096-entry limit.".into());
    }
    let mut seen_ordinals = BTreeSet::new();
    // Map folded relative path -> (is_dir, explicit_marker).
    let mut occupied = BTreeMap::<String, (bool, bool)>::new();
    let mut validated = Vec::with_capacity(members.len());
    for m in members {
        if !seen_ordinals.insert(m.ordinal) {
            return Err("Duplicate archive member ordinal in write plan.".into());
        }
        if m.is_symlink_or_special {
            return Err(
                "Symbolic links and special entries cannot be extracted or archived.".into(),
            );
        }
        if let Some(reason) = &m.unsupported_reason {
            return Err(reason.clone());
        }
        let raw = m.name.as_str();
        if raw.is_empty() || raw.len() > MAX_MEMBER_NAME_BYTES {
            return Err("Archive member name length is outside safe bounds.".into());
        }
        if raw.starts_with('/')
            || raw.starts_with('\\')
            || raw.contains('\\')
            || raw.contains(':')
            || raw.chars().any(|c| {
                c.is_control()
                    || matches!(
                        c as u32,
                        0x061C | 0x200E | 0x200F | 0x202A..=0x202E | 0x2066..=0x2069
                    )
            })
        {
            return Err("Archive member path contains forbidden characters or separators.".into());
        }
        let body = if m.is_dir {
            raw.strip_suffix('/')
                .ok_or("Directory member is missing its trailing slash.")?
        } else {
            if raw.ends_with('/') {
                return Err("File member may not end with a slash.".into());
            }
            raw
        };
        if body.is_empty() {
            return Err("Archive member name may not be empty.".into());
        }
        let parts: Vec<&str> = body.split('/').collect();
        if parts.len() > MAX_MEMBER_DEPTH {
            return Err("Archive member nesting exceeds the 64-folder depth limit.".into());
        }
        let mut prefix_folded = String::new();
        for (idx, part) in parts.iter().enumerate() {
            ffinder_gui::validate_file_name(part)?;
            let folded_part = ffinder_gui::fold_name(part);
            if !prefix_folded.is_empty() {
                prefix_folded.push('/');
            }
            prefix_folded.push_str(&folded_part);
            let is_last = idx + 1 == parts.len();
            if !is_last {
                match occupied.get(&prefix_folded) {
                    Some((false, _)) => {
                        return Err(
                            "Archive member path conflicts with a file of the same name.".into(),
                        );
                    }
                    Some((true, _)) => {}
                    None => {
                        occupied.insert(prefix_folded.clone(), (true, false));
                    }
                }
            } else {
                match occupied.get(&prefix_folded) {
                    Some((true, false)) if m.is_dir => {
                        // Explicit directory marker appearing after a child member is allowed once.
                        occupied.insert(prefix_folded.clone(), (true, true));
                    }
                    Some(_) => {
                        return Err(
                            "Archive contains duplicate, case-colliding, or conflicting member paths."
                                .into(),
                        );
                    }
                    None => {
                        occupied.insert(prefix_folded.clone(), (m.is_dir, true));
                    }
                }
            }
        }
        validated.push(ValidatedMember {
            ordinal: m.ordinal,
            components: parts.into_iter().map(str::to_owned).collect(),
            is_dir: m.is_dir,
        });
    }
    Ok(validated)
}

fn random_stage_name() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let pid = u128::from(std::process::id());
    let mut hash = nanos ^ (pid << 64) ^ 0x9E37_79B9_7F4A_7C15_D1B5_4A32_D192_ED03u128;
    hash = hash.wrapping_mul(0xBF58_476D_1CE4_E5B9u128);
    hash ^= hash >> 31;
    format!(".ffinder-{hash:032x}.tmp")
}

/// Reviewed single-disk ZIP creation (`120 s` deadline, no overwrite, sibling
/// private temp verified for exact ordered manifest + sizes + CRC32 before
/// single atomic no-replace publication).
pub fn create_archive_local(
    sources: &[(String, String)],
    destination: &str,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    use crate::file_actions::checked;
    use std::io::{Read, Seek, SeekFrom, Write};
    use std::sync::atomic::Ordering;
    use std::time::Instant;
    use windows_sys::Win32::Foundation::GENERIC_READ;

    if cancel.load(Ordering::Relaxed) {
        return Err("Archive creation cancelled.".into());
    }
    if sources.is_empty() || sources.len() > MAX_ZIP_ENTRIES {
        return Err("Select 1 to 4,096 files to archive.".into());
    }
    let started = Instant::now();
    let dest_path = std::path::Path::new(destination);
    if dest_path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
    {
        return Err("JAR archives are read-only in FFinder.".into());
    }
    checked::user_path(dest_path, false)
        .map_err(|_| "Destination path is invalid or protected.")?;
    let dest_parent = dest_path.parent().ok_or("Missing destination folder.")?;
    let parent_pins = checked::pin_directory(dest_parent)
        .map_err(|_| "Destination folder could not be verified.")?;
    let parent_handle = parent_pins
        .last()
        .ok_or("Could not pin destination parent folder.")?;
    if checked::occupant(dest_path)
        .map_err(|_| "Destination path could not be checked safely.")?
        .is_some()
    {
        return Err("Destination archive already exists; FFinder never overwrites files.".into());
    }
    let specs: Vec<MemberSpec> = sources
        .iter()
        .enumerate()
        .map(|(i, (_, member_name))| MemberSpec {
            ordinal: i as u32,
            name: member_name.clone(),
            is_dir: member_name.ends_with('/'),
            is_symlink_or_special: false,
            unsupported_reason: None,
        })
        .collect();
    let validated = validate_write_plan(&specs)?;
    let dest_folded = ffinder_gui::fold_name(destination);
    let mut total_src_bytes = 0u64;
    for (src, vm) in sources.iter().map(|(s, _)| s).zip(&validated) {
        let src_folded = ffinder_gui::fold_name(src);
        let src_trimmed = src_folded.trim_end_matches('\\');
        if src_folded == dest_folded || dest_folded.starts_with(&format!("{src_trimmed}\\")) {
            return Err("Destination archive cannot be inside a selected source path.".into());
        }
        if vm.is_dir {
            continue;
        }
        let meta_item = checked::item(std::path::Path::new(src), GENERIC_READ, false)
            .map_err(|_| "A selected source file could not be opened safely.".to_owned())?;
        if meta_item.stamp.directory {
            return Err(
                "Pass explicit member files rather than raw directories when creating archives."
                    .into(),
            );
        }
        total_src_bytes = total_src_bytes
            .checked_add(meta_item.stamp.size)
            .ok_or("Source size overflow.")?;
        if total_src_bytes >= MAX_RAW_ARCHIVE_BYTES {
            return Err("Selected files exceed the 4 GiB standard ZIP limit.".into());
        }
    }

    let tmp_path = dest_parent.join(random_stage_name());
    let mut tmp_file = checked::create_stage_file_relative(parent_handle, &tmp_path)?;

    let write_res: Result<Vec<(String, u64, u32)>, String> = (|| {
        let mut expected_manifest = Vec::with_capacity(sources.len());
        let mut writer = zip::ZipWriter::new(&mut tmp_file);
        for ((src, member_name), vm) in sources.iter().zip(&validated) {
            if cancel.load(Ordering::Relaxed) {
                return Err("Archive creation cancelled.".into());
            }
            if started.elapsed() >= crate::extract::ZIP_JOB_DEADLINE {
                return Err("Archive creation exceeded the 120 s deadline.".into());
            }
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            if vm.is_dir {
                writer
                    .add_directory(member_name.as_str(), opts)
                    .map_err(|_| "Could not write archive directory entry.".to_owned())?;
                expected_manifest.push((member_name.clone(), 0u64, 0u32));
                continue;
            }
            let mut item = checked::item(std::path::Path::new(src), GENERIC_READ, false)?;
            if item.stamp.directory {
                return Err("Source changed to a directory during archiving.".into());
            }
            writer
                .start_file(member_name.as_str(), opts)
                .map_err(|_| "Could not start archive member.".to_owned())?;
            let mut hasher = crc32fast::Hasher::new();
            let mut written = 0u64;
            let mut buf = [0u8; 64 * 1024];
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Archive creation cancelled.".into());
                }
                if started.elapsed() >= crate::extract::ZIP_JOB_DEADLINE {
                    return Err("Archive creation exceeded the 120 s deadline.".into());
                }
                let n = item
                    .file
                    .read(&mut buf)
                    .map_err(|_| "Could not read source file during archiving.".to_owned())?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
                written = written
                    .checked_add(n as u64)
                    .ok_or("Archived member size overflow.")?;
                writer
                    .write_all(&buf[..n])
                    .map_err(|_| "Could not write archive bytes (disk may be full).".to_owned())?;
            }
            let after = checked::stamp(&item.file)?;
            if !checked::same_object(item.stamp, after) || item.stamp.modified != after.modified {
                return Err("A source file changed while creating the archive.".into());
            }
            if written != item.stamp.size {
                return Err("Source file size changed while creating the archive.".into());
            }
            expected_manifest.push((member_name.clone(), written, hasher.finalize()));
        }
        writer
            .finish()
            .map_err(|_| "Could not finalize archive (disk may be full).".to_owned())?;
        tmp_file
            .flush()
            .map_err(|_| "Could not flush staging archive (disk may be full).".to_owned())?;
        Ok(expected_manifest)
    })();

    let expected_manifest = match write_res {
        Ok(m) => m,
        Err(err) => {
            let _ = checked::delete_by_handle(&tmp_file);
            return Err(err);
        }
    };

    // Re-read and verify exact ordered manifest, sizes, and CRC32 before publish.
    struct FileRange<'a> {
        file: &'a mut std::fs::File,
        len: u64,
        raw_read: u64,
    }
    impl ReadRange for FileRange<'_> {
        fn len(&self) -> u64 {
            self.len
        }
        fn read_at(&mut self, offset: u64, len: usize) -> Result<Vec<u8>, String> {
            let mut buf = vec![0u8; len];
            self.file
                .seek(SeekFrom::Start(offset))
                .and_then(|_| self.file.read_exact(&mut buf))
                .map_err(|_| "Could not verify written staging archive.".to_owned())?;
            self.raw_read = self.raw_read.saturating_add(len as u64);
            Ok(buf)
        }
        fn raw_bytes_read(&self) -> u64 {
            self.raw_read
        }
    }
    let tmp_len = match tmp_file.metadata() {
        Ok(m) => m.len(),
        Err(_) => {
            let _ = checked::delete_by_handle(&tmp_file);
            return Err("Could not inspect written staging archive.".into());
        }
    };
    let verify_res: Result<(), String> = (|| {
        let mut fr = FileRange {
            file: &mut tmp_file,
            len: tmp_len,
            raw_read: 0,
        };
        let parsed = parse_zip(&mut fr, false)?;
        if parsed.entries.len() != expected_manifest.len() {
            return Err("Staging archive entry count mismatch.".into());
        }
        let mut budget = MAX_JOB_EXPANDED_BYTES;
        for (entry, (exp_name, exp_sz, exp_crc)) in parsed.entries.iter().zip(&expected_manifest) {
            if &entry.name != exp_name
                || entry.uncompressed_size != *exp_sz
                || (!entry.is_dir && entry.crc32 != *exp_crc)
            {
                return Err("Staging archive manifest verification failed.".into());
            }
            if !entry.is_dir {
                stream_member(&mut fr, entry, &mut budget, |_| Ok(()))?;
            }
        }
        Ok(())
    })();
    if let Err(err) = verify_res {
        let _ = checked::delete_by_handle(&tmp_file);
        return Err(err);
    }
    // Publish using the exact still-open verified staging handle (never drop/reopen).
    if checked::publish(&tmp_file, dest_path, false).is_err() {
        let _ = checked::delete_by_handle(&tmp_file);
        return Err("Could not publish the verified archive without overwriting.".into());
    }
    Ok(())
}

/// Walks a staging tree to confirm that every directory and regular file
/// matches the reviewed manifest with zero extra entries or reparse points.
pub fn verify_staging_tree_manifest(
    stage_root: &std::path::Path,
    expected_files: &std::collections::BTreeMap<String, u64>,
    expected_dirs: &std::collections::BTreeSet<String>,
) -> Result<(), String> {
    verify_staging_tree_manifest_checked(stage_root, expected_files, expected_dirs, None)
}

type OwnedStamps<'a> = &'a [(String, ffinder_gui::FileStamp)];

/// Manifest verification with optional live object-identity and link-count checks.
pub fn verify_staging_tree_manifest_checked(
    stage_root: &std::path::Path,
    expected_files: &std::collections::BTreeMap<String, u64>,
    expected_dirs: &std::collections::BTreeSet<String>,
    owned: Option<(OwnedStamps<'_>, OwnedStamps<'_>)>,
) -> Result<(), String> {
    use crate::file_actions::checked;
    use std::os::windows::fs::MetadataExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_STANDARD_INFO, FileStandardInfo, GetFileInformationByHandleEx,
    };
    let mut found_files = std::collections::BTreeMap::<String, u64>::new();
    let mut found_dirs = std::collections::BTreeSet::<String>::new();
    let mut stack = vec![(stage_root.to_path_buf(), String::new())];
    while let Some((dir, rel_prefix)) = stack.pop() {
        let entries = std::fs::read_dir(&dir)
            .map_err(|_| "Could not verify staged extraction directory.".to_owned())?;
        for entry in entries {
            let entry = entry
                .map_err(|_| "Could not read staged extraction directory entry.".to_owned())?;
            let path = entry.path();
            let meta = std::fs::symlink_metadata(&path)
                .map_err(|_| "Could not inspect staged extraction entry.".to_owned())?;
            if meta.file_attributes() & 0x400 != 0 {
                return Err("Unexpected link found in staged extraction directory.".into());
            }
            let leaf = entry
                .file_name()
                .to_str()
                .ok_or("Unexpected non-UTF-8 name in staged extraction directory.")?
                .to_owned();
            let rel = if rel_prefix.is_empty() {
                leaf
            } else {
                format!("{rel_prefix}/{leaf}")
            };
            if meta.is_dir() {
                if let Some((_, dirs)) = owned {
                    let (_, st) = checked::inspect_staged_entry(&path)
                        .map_err(|_| "Could not verify staged directory identity.".to_owned())?;
                    let folded = ffinder_gui::fold_name(&rel);
                    let ok = dirs.iter().any(|(r, expected_st)| {
                        ffinder_gui::fold_name(r) == folded
                            && checked::same_object(st, *expected_st)
                    });
                    if !ok {
                        return Err("Staged directory identity changed before publication.".into());
                    }
                }
                found_dirs.insert(rel.clone());
                stack.push((path, rel));
            } else if meta.is_file() {
                if let Some((files, _)) = owned {
                    let (f, st) = checked::inspect_staged_entry(&path)
                        .map_err(|_| "Could not verify staged file identity.".to_owned())?;
                    let mut info = FILE_STANDARD_INFO::default();
                    // SAFETY: info buffer matches FileStandardInfo size for open live handle.
                    let ok_links = unsafe {
                        GetFileInformationByHandleEx(
                            f.as_raw_handle(),
                            FileStandardInfo,
                            (&raw mut info).cast(),
                            size_of::<FILE_STANDARD_INFO>() as u32,
                        )
                    };
                    if ok_links == 0 || info.NumberOfLinks != 1 || info.DeletePending {
                        return Err("Staged file has unexpected links or pending delete.".into());
                    }
                    let folded = ffinder_gui::fold_name(&rel);
                    let ok = files.iter().any(|(r, expected_st)| {
                        ffinder_gui::fold_name(r) == folded
                            && checked::same_object(st, *expected_st)
                    });
                    if !ok {
                        return Err("Staged file identity changed before publication.".into());
                    }
                }
                found_files.insert(rel, meta.len());
            } else {
                return Err("Unexpected non-regular entry found in staged extraction tree.".into());
            }
        }
    }
    if &found_dirs != expected_dirs || &found_files != expected_files {
        return Err("Staged extraction tree does not match the reviewed manifest.".into());
    }
    Ok(())
}

/// Ownership-checked cleanup for private staging trees using live-handle
/// `FileDispositionInfo` (never drops between check and unlink, never calls
/// `remove_dir_all`). If the staging root was substituted or contains foreign
/// entries, preserves it and exposes its location for manual recovery.
pub fn safe_cleanup_staging_tree(
    stage_root: &std::path::Path,
    expected_root_stamp: ffinder_gui::FileStamp,
    owned_files: &[(String, ffinder_gui::FileStamp)],
    owned_dirs: &[(String, ffinder_gui::FileStamp)],
) -> Result<(), String> {
    use crate::file_actions::checked;
    let recovery_err = || {
        format!(
            "Staging folder changed or contains unexpected items; preserved for manual recovery at {}",
            stage_root.display()
        )
    };
    let _root_check = checked::open_owned_for_delete(stage_root, expected_root_stamp, true)
        .map_err(|_| recovery_err())?;
    for (rel, exp_stamp) in owned_files.iter().rev() {
        let target = stage_root.join(rel.replace('/', "\\"));
        let h = checked::open_owned_for_delete(&target, *exp_stamp, false)
            .map_err(|_| recovery_err())?;
        checked::delete_by_handle(&h).map_err(|_| recovery_err())?;
    }
    for (rel, exp_stamp) in owned_dirs.iter().rev() {
        let target = stage_root.join(rel.replace('/', "\\"));
        let h = checked::open_owned_for_delete(&target, *exp_stamp, true)
            .map_err(|_| recovery_err())?;
        checked::delete_by_handle(&h).map_err(|_| recovery_err())?;
    }
    checked::delete_by_handle(&_root_check).map_err(|_| recovery_err())
}

/// Safe reviewed extraction using the current executable as the Low-IL worker.
pub fn extract_archive_local(
    archive_path: &str,
    expected: Option<ffinder_gui::FileStamp>,
    selected_ordinals: &[u32],
    destination: &str,
    expanded_budget: u64,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|_| "Cannot locate worker binary.".to_owned())?;
    extract_archive_local_with_exe(
        &exe,
        archive_path,
        expected,
        selected_ordinals,
        destination,
        expanded_budget,
        cancel,
    )
}

/// Safe reviewed extraction using an explicit worker executable path (used by
/// integration tests targeting `CARGO_BIN_EXE_ffinder`).
pub fn extract_archive_local_with_exe(
    worker_exe: &std::path::Path,
    archive_path: &str,
    expected: Option<ffinder_gui::FileStamp>,
    selected_ordinals: &[u32],
    destination: &str,
    expanded_budget: u64,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<(), String> {
    use crate::file_actions::checked;
    use std::collections::{BTreeMap, BTreeSet};
    use std::io::Write;
    use std::sync::atomic::Ordering;
    use windows_sys::Win32::Foundation::GENERIC_READ;

    if cancel.load(Ordering::Relaxed) {
        return Err("Archive extraction cancelled.".into());
    }
    let archive_ref = std::path::Path::new(archive_path);
    if archive_ref
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("jar"))
    {
        return Err("JAR archives are read-only in FFinder.".into());
    }
    let dest_path = std::path::Path::new(destination);
    checked::user_path(dest_path, false)
        .map_err(|_| "Destination path is invalid or protected.")?;
    let dest_parent = dest_path.parent().ok_or("Missing destination folder.")?;
    let parent_pins = checked::pin_directory(dest_parent)
        .map_err(|_| "Destination folder could not be verified.")?;
    let parent_handle = parent_pins
        .last()
        .ok_or("Could not pin destination parent folder.")?;
    if checked::occupant(dest_path)
        .map_err(|_| "Destination path could not be checked safely.")?
        .is_some()
    {
        return Err("Destination folder already exists; FFinder never overwrites folders.".into());
    }

    let mut container = checked::item(archive_ref, GENERIC_READ, false)
        .map_err(|_| "Could not open archive safely.".to_owned())?;
    if container.stamp.directory {
        return Err("Folders cannot be extracted as archives.".into());
    }
    if let Some(exp) = expected
        && (!checked::same_object(container.stamp, exp) || container.stamp.modified != exp.modified)
    {
        return Err("Archive changed before extraction began.".into());
    }
    // Capture :Zone.Identifier:$DATA relative to the open verified handle.
    let zone = checked::read_zone_identifier(&container.file)?;

    let listing = crate::extract::inspect_archive_file_with_exe(
        worker_exe,
        &mut container.file,
        container.stamp.size,
        false,
        cancel,
    )?;
    let mut specs = Vec::with_capacity(selected_ordinals.len());
    let mut sizes_by_ord = BTreeMap::new();
    for &ord in selected_ordinals {
        let member = listing
            .members
            .get(ord as usize)
            .ok_or("Selected archive member ordinal does not exist.")?;
        sizes_by_ord.insert(ord, member.uncompressed_size);
        specs.push(MemberSpec {
            ordinal: member.ordinal,
            name: member.name.clone(),
            is_dir: member.is_dir,
            is_symlink_or_special: member.is_symlink_or_special,
            unsupported_reason: member.unsupported_reason.clone(),
        });
    }
    let validated = validate_write_plan(&specs)?;
    let mut budget = expanded_budget.min(MAX_JOB_EXPANDED_BYTES);
    let total_needed = validated
        .iter()
        .filter(|v| !v.is_dir)
        .try_fold(0u64, |acc, v| {
            acc.checked_add(sizes_by_ord.get(&v.ordinal).copied().unwrap_or(0))
        })
        .ok_or("Selected archive members overflow expanded size limit.")?;
    if total_needed > budget {
        return Err("Selected archive members exceed the expanded byte budget.".into());
    }

    let stage_path = dest_parent.join(random_stage_name());
    let stage_dir_handle = checked::create_stage_directory(parent_handle, &stage_path)?;
    let stage_root_stamp = checked::stamp(&stage_dir_handle)?;
    let mut owned_dirs: Vec<(String, ffinder_gui::FileStamp)> = Vec::new();
    let mut owned_files: Vec<(String, ffinder_gui::FileStamp)> = Vec::new();
    let mut dir_handles: BTreeMap<String, (String, std::fs::File)> = BTreeMap::new();
    let mut expected_dirs = BTreeSet::new();
    let mut expected_files = BTreeMap::new();

    let stage_res: Result<(), String> = (|| {
        let ensure_dir = |components: &[String],
                          dir_handles: &mut BTreeMap<String, (String, std::fs::File)>,
                          owned_dirs: &mut Vec<(String, ffinder_gui::FileStamp)>,
                          expected_dirs: &mut BTreeSet<String>|
         -> Result<(), String> {
            let mut rel = String::new();
            let mut cur_path = stage_path.clone();
            for comp in components {
                let parent_key = ffinder_gui::fold_name(&rel);
                let parent_ref = if rel.is_empty() {
                    &stage_dir_handle
                } else {
                    &dir_handles
                        .get(&parent_key)
                        .ok_or("Internal staging directory handle missing.")?
                        .1
                };
                if !rel.is_empty() {
                    rel.push('/');
                }
                let next_folded = ffinder_gui::fold_name(&format!("{rel}{comp}"));
                if let Some((canon_rel, _)) = dir_handles.get(&next_folded) {
                    rel = canon_rel.clone();
                    cur_path = stage_path.join(canon_rel.replace('/', "\\"));
                } else {
                    rel.push_str(comp);
                    cur_path.push(comp);
                    let h = checked::create_directory(parent_ref, &cur_path)?;
                    let st = checked::stamp(&h)?;
                    owned_dirs.push((rel.clone(), st));
                    expected_dirs.insert(rel.clone());
                    dir_handles.insert(next_folded, (rel.clone(), h));
                }
            }
            Ok(())
        };

        for vm in &validated {
            if cancel.load(Ordering::Relaxed) {
                return Err("Archive extraction cancelled.".into());
            }
            if vm.is_dir {
                ensure_dir(
                    &vm.components,
                    &mut dir_handles,
                    &mut owned_dirs,
                    &mut expected_dirs,
                )?;
                continue;
            }
            let (file_leaf, parent_comps) = vm
                .components
                .split_last()
                .ok_or("Invalid file component list.")?;
            if !parent_comps.is_empty() {
                ensure_dir(
                    parent_comps,
                    &mut dir_handles,
                    &mut owned_dirs,
                    &mut expected_dirs,
                )?;
            }
            let parent_key = ffinder_gui::fold_name(&parent_comps.join("/"));
            let (canon_parent_rel, parent_ref) = if parent_comps.is_empty() {
                (String::new(), &stage_dir_handle)
            } else {
                let (c, f) = dir_handles
                    .get(&parent_key)
                    .ok_or("Missing pinned parent folder during extraction.")?;
                (c.clone(), f)
            };
            let full_rel = if canon_parent_rel.is_empty() {
                file_leaf.clone()
            } else {
                format!("{canon_parent_rel}/{file_leaf}")
            };
            let out_path = if canon_parent_rel.is_empty() {
                stage_path.join(file_leaf)
            } else {
                stage_path
                    .join(canon_parent_rel.replace('/', "\\"))
                    .join(file_leaf)
            };
            let mut out_file = checked::create_file_relative(parent_ref, &out_path)?;
            let out_stamp = checked::stamp(&out_file)?;
            owned_files.push((full_rel.clone(), out_stamp));
            let reviewed = listing
                .members
                .get(vm.ordinal as usize)
                .ok_or("Selected archive member ordinal vanished.")?;
            let (exp_sz, exp_crc, written, act_crc) =
                crate::extract::extract_archive_member_with_exe(
                    worker_exe,
                    &mut container.file,
                    container.stamp.size,
                    vm.ordinal,
                    budget,
                    cancel,
                    |chunk| {
                        out_file.write_all(chunk).map_err(|_| {
                            "Could not write extracted member (disk may be full).".to_owned()
                        })
                    },
                )?;
            if exp_sz != reviewed.uncompressed_size
                || exp_crc != reviewed.crc32
                || act_crc != reviewed.crc32
            {
                return Err("Extracted member disagreed with reviewed archive inspection.".into());
            }
            out_file
                .flush()
                .map_err(|_| "Could not flush extracted member (disk may be full).".to_owned())?;
            if let Some(zone_bytes) = &zone {
                checked::write_zone_identifier(&out_file, zone_bytes)?;
            }
            budget = budget
                .checked_sub(written)
                .ok_or("Expanded byte budget exceeded.")?;
            expected_files.insert(full_rel, written);
            drop(out_file);
        }
        // Drop all child dir handles so NTFS allows renaming stage_dir_handle.
        dir_handles.clear();
        verify_staging_tree_manifest_checked(
            &stage_path,
            &expected_files,
            &expected_dirs,
            Some((&owned_files, &owned_dirs)),
        )?;
        let after = checked::stamp(&container.file)?;
        if !checked::same_object(container.stamp, after)
            || container.stamp.modified != after.modified
        {
            return Err("Archive changed during extraction; nothing was published.".into());
        }
        Ok(())
    })();

    dir_handles.clear();
    if let Err(err) = stage_res {
        drop(stage_dir_handle);
        return match safe_cleanup_staging_tree(
            &stage_path,
            stage_root_stamp,
            &owned_files,
            &owned_dirs,
        ) {
            Ok(()) => Err(err),
            Err(recovery) => Err(format!("{err} ({recovery})")),
        };
    }

    if let Err(err) = checked::publish(&stage_dir_handle, dest_path, false) {
        drop(stage_dir_handle);
        return match safe_cleanup_staging_tree(
            &stage_path,
            stage_root_stamp,
            &owned_files,
            &owned_dirs,
        ) {
            Ok(()) => Err(err),
            Err(recovery) => Err(format!("{err} ({recovery})")),
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    fn make_zip(entries: &[(&str, &[u8], zip::CompressionMethod)]) -> Vec<u8> {
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut cursor);
            for (name, body, method) in entries {
                let opts = zip::write::SimpleFileOptions::default().compression_method(*method);
                if name.ends_with('/') {
                    z.add_directory(*name, opts).unwrap();
                } else {
                    z.start_file(*name, opts).unwrap();
                    z.write_all(body).unwrap();
                }
            }
            z.finish().unwrap();
        }
        cursor.into_inner()
    }

    fn build_raw_zip(entries: &[(&str, &[u8], u16, u16, u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, body, flags, version_made_by, external_attrs) in entries {
            let local_off = out.len() as u32;
            let crc = crc32fast::hash(body);
            let name_b = name.as_bytes();
            let sz = body.len() as u32;
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&flags.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&sz.to_le_bytes());
            out.extend_from_slice(&sz.to_le_bytes());
            out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_b);
            out.extend_from_slice(body);

            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&version_made_by.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&flags.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&sz.to_le_bytes());
            cd.extend_from_slice(&sz.to_le_bytes());
            cd.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&external_attrs.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(name_b);
        }
        let cd_off = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn parses_duplicate_names_and_jar_read_only_without_collapsing() {
        let bytes = build_raw_zip(&[
            ("dir/", b"", FLAG_UTF8, 0x0014, 0x10),
            ("dir/a.txt", b"first", FLAG_UTF8, 0x0014, 0x20),
            ("dir/a.txt", b"second", FLAG_UTF8, 0x0014, 0x20),
            ("ü/日本語.txt", b"uni", FLAG_UTF8, 0x0014, 0x20),
            (
                "enc.txt",
                b"cipher",
                FLAG_UTF8 | FLAG_ENCRYPTED,
                0x0014,
                0x20,
            ),
            (
                "link",
                b"/etc/passwd",
                FLAG_UTF8,
                0x0314,
                0o120_777u32 << 16,
            ),
        ]);
        let mut r = SliceReader::new(&bytes);
        let parsed = parse_zip(&mut r, true).unwrap();
        assert!(parsed.read_only);
        assert_eq!(parsed.entries.len(), 6);
        assert_eq!(parsed.entries[1].ordinal, 1);
        assert_eq!(parsed.entries[2].ordinal, 2);
        assert_eq!(parsed.entries[1].name, "dir/a.txt");
        assert_eq!(parsed.entries[2].name, "dir/a.txt");
        assert_ne!(parsed.entries[1].crc32, parsed.entries[2].crc32);
        assert!(parsed.entries[0].is_dir);
        assert!(parsed.entries[4].unsupported_reason.is_some());
        assert!(parsed.entries[5].is_symlink_or_special);
        assert!(parsed.entries[5].unsupported_reason.is_some());

        let safe_report = verify_zip(
            &mut SliceReader::new(&bytes),
            true,
            &[0, 1, 2, 3],
            MAX_JOB_EXPANDED_BYTES,
        );
        assert_eq!(safe_report.status, IntegrityStatus::Verified);
        assert_eq!(safe_report.verified_count, 4);
        assert_eq!(safe_report.failed_count, 0);

        let all_report = verify_zip(
            &mut SliceReader::new(&bytes),
            true,
            &[],
            MAX_JOB_EXPANDED_BYTES,
        );
        assert_eq!(all_report.status, IntegrityStatus::Incomplete);
        assert_eq!(all_report.verified_count, 4);
        assert_eq!(all_report.incomplete_count, 2);
    }

    #[test]
    fn detects_late_corruption_lying_size_budget_and_truncation() {
        let big = vec![b'A'; 4096];
        let mut bytes = make_zip(&[("payload.bin", &big, zip::CompressionMethod::Stored)]);
        // Flip a byte late inside the stored payload to break CRC32.
        let parsed = parse_zip(&mut SliceReader::new(&bytes), false).unwrap();
        let late = (parsed.entries[0].data_end - 1) as usize;
        bytes[late] ^= 0xFF;
        let bad_crc = verify_zip(
            &mut SliceReader::new(&bytes),
            false,
            &[],
            MAX_JOB_EXPANDED_BYTES,
        );
        assert_eq!(bad_crc.status, IntegrityStatus::Failed);
        assert_eq!(bad_crc.failed_count, 1);

        // Excess expansion budget reports Incomplete, never Verified.
        let good = make_zip(&[("payload.bin", &big, zip::CompressionMethod::Deflated)]);
        let over_budget = verify_zip(&mut SliceReader::new(&good), false, &[], 512);
        assert_eq!(over_budget.status, IntegrityStatus::Incomplete);
        assert_eq!(over_budget.incomplete_count, 1);

        // Lying uncompressed size in central + local headers fails closed.
        let mut lying = make_zip(&[("a.txt", b"hello world", zip::CompressionMethod::Stored)]);
        let p = parse_zip(&mut SliceReader::new(&lying), false).unwrap();
        let lh_uncomp = p.entries[0].local_header_offset as usize + 22;
        let cd_uncomp = p.cd_offset as usize + 24;
        lying[lh_uncomp..lh_uncomp + 4].copy_from_slice(&5u32.to_le_bytes());
        lying[cd_uncomp..cd_uncomp + 4].copy_from_slice(&5u32.to_le_bytes());
        let lying_res = verify_zip(
            &mut SliceReader::new(&lying),
            false,
            &[],
            MAX_JOB_EXPANDED_BYTES,
        );
        assert_eq!(lying_res.status, IntegrityStatus::Failed);

        // Truncated archive rejected cleanly.
        let truncated = &good[..good.len() / 2];
        assert!(parse_zip(&mut SliceReader::new(truncated), false).is_err());

        // Mismatched local vs central name rejected cleanly.
        let mut mismatch = make_zip(&[("a.txt", b"hi", zip::CompressionMethod::Stored)]);
        let mp = parse_zip(&mut SliceReader::new(&mismatch), false).unwrap();
        let lh_name = mp.entries[0].local_header_offset as usize + 30;
        mismatch[lh_name] = b'b';
        assert!(parse_zip(&mut SliceReader::new(&mismatch), false).is_err());

        // Trailing data after EOCD rejected.
        let mut trailing = good.clone();
        trailing.extend_from_slice(b"junk");
        assert!(parse_zip(&mut SliceReader::new(&trailing), false).is_err());
    }

    #[test]
    fn bounded_seeded_zip_and_lnk_fuzz_batch_never_panics() {
        let mut seed = 0xC3C4_0002_DEAD_BEEFu64;
        for _ in 0..2_000 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let len = ((seed >> 32) as usize) % 128;
            let mut buf = Vec::with_capacity(len);
            if len >= 4 && (seed & 3) == 0 {
                buf.extend_from_slice(b"PK\x05\x06");
            }
            while buf.len() < len {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                buf.push((seed >> 48) as u8);
            }
            let _ = parse_zip(&mut SliceReader::new(&buf), false);
            let _ = crate::extract::parse_lnk_local_target(&buf);
            let _ = crate::extract::parse_lnk_for_launch(&buf);
        }
    }
}
