//! Windows host adapter for the read-only `ffinder mcp` stdio server
//! (ADR 0018). Zero `unsafe` blocks: reuses existing A2, B3, C3, and
//! `TrustedStore` boundaries directly.

#![cfg(windows)]

use crate::file_actions::{checked, collections};
use ffinder_api::{
    ApiError, ApiErrorCode, ApiPolicy, ArchiveListingInfo, ArchiveMemberInfo, ExtractedDocument,
    IndexClient, LocalToolHost, ReadOnlyApi, normalize_local_root,
};
use ffinder_gui::ExtractionStatus;
use ffinder_ipc::{ClientIdentity, IpcRequest, IpcResponse, NamedPipeName, NamedPipeTransport};
use ffinder_user_profile::collections::FileStamp;
use ffinder_user_profile::tags::TagCatalog;
use std::fs::File;
use std::io::{self, BufReader};
use std::path::Path;
use std::sync::atomic::AtomicBool;
use windows_sys::Win32::Foundation::GENERIC_READ;

const USAGE: &str = "usage: ffinder mcp [--root <dir>]... [--allow-content] [--allow-archives] [--allow-tags] [--pipe <segment>]";
const MAX_ARCHIVE_BYTES: u64 = u32::MAX as u64;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct McpCliConfig {
    pub raw_roots: Vec<String>,
    pub allow_content: bool,
    pub allow_archives: bool,
    pub allow_tags: bool,
    pub pipe_segment: Option<String>,
    pub show_help: bool,
}

pub fn parse_mcp_args(args: &[String]) -> Result<McpCliConfig, String> {
    let mut cfg = McpCliConfig {
        raw_roots: Vec::new(),
        allow_content: false,
        allow_archives: false,
        allow_tags: false,
        pipe_segment: None,
        show_help: false,
    };
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--root" => {
                let dir = iter
                    .next()
                    .ok_or_else(|| "--root requires a local folder path.".to_owned())?;
                cfg.raw_roots.push(dir.clone());
            }
            "--allow-content" => cfg.allow_content = true,
            "--allow-archives" => cfg.allow_archives = true,
            "--allow-tags" => cfg.allow_tags = true,
            "--pipe" => {
                let seg = iter
                    .next()
                    .ok_or_else(|| "--pipe requires a pipe segment name.".to_owned())?;
                cfg.pipe_segment = Some(seg.clone());
            }
            "--help" | "-h" => cfg.show_help = true,
            other => return Err(format!("unknown mcp option: {other}")),
        }
    }
    Ok(cfg)
}

fn validate_mcp_root(raw: &str) -> Result<String, String> {
    let norm = normalize_local_root(raw)?;
    let p = Path::new(&norm);
    // Reject symlinks/junctions, non-NTFS drives, and non-directories via A2.
    let _pins = checked::pin_directory(p)?;
    if checked::in_private_data(p)? {
        return Err("FFinder private data folders cannot be granted as an MCP root.".into());
    }
    let canon = std::fs::canonicalize(p)
        .map_err(|_| "Could not resolve the requested --root folder.".to_owned())?;
    let text = canon.to_string_lossy();
    let stripped = text.strip_prefix(r"\\?\").unwrap_or(&text);
    let clean = normalize_local_root(stripped)?;
    if checked::in_private_data(Path::new(&clean))? {
        return Err("FFinder private data folders cannot be granted as an MCP root.".into());
    }
    Ok(clean)
}

struct NamedPipeIndexClient {
    pipe: NamedPipeName,
    identity: ClientIdentity,
}

impl NamedPipeIndexClient {
    fn connect(pipe_segment: Option<&str>) -> Result<Self, String> {
        let pipe = match pipe_segment {
            Some(seg) => NamedPipeName::new(seg)
                .map_err(|_| "Invalid --pipe segment; expected a project-owned ffinder-* name.")?,
            None => NamedPipeName::for_current_user()
                .map_err(|_| "Could not resolve the current user's FFinder service pipe.")?,
        };
        let sid = ffinder_ipc::current_process_user_sid().unwrap_or_else(|_| "MCP".into());
        Ok(Self {
            pipe,
            identity: ClientIdentity::local_user(sid),
        })
    }
}

impl IndexClient for NamedPipeIndexClient {
    fn send(&mut self, request: IpcRequest) -> Result<IpcResponse, ApiError> {
        NamedPipeTransport::send_request(&self.pipe, self.identity.clone(), request).map_err(|_| {
            ApiError::service_unavailable(
                "FFinder background service is not running. Start FFinder and retry.",
            )
        })
    }
}

struct WindowsLocalToolHost;

impl LocalToolHost for WindowsLocalToolHost {
    fn open_verified_file(
        &self,
        path: &Path,
        max_bytes: u64,
    ) -> Result<(File, FileStamp), ApiError> {
        let item = checked::item(path, GENERIC_READ, false)
            .map_err(|_| ApiError::permission_denied("File could not be opened safely."))?;
        if item.stamp.directory {
            return Err(ApiError::invalid_argument(
                "Expected a regular file, not a folder.",
            ));
        }
        if item.stamp.size > max_bytes {
            return Err(ApiError::new(
                ApiErrorCode::LimitExceeded,
                "File exceeds the configured size limit.",
            ));
        }
        checked::unique(&item.file).map_err(|_| {
            ApiError::permission_denied("Hard-linked files are skipped for root containment.")
        })?;
        Ok((item.file, item.stamp))
    }

    fn extract_document(
        &self,
        ext: &str,
        bytes: &[u8],
        cancel: &AtomicBool,
    ) -> Result<ExtractedDocument, ApiError> {
        let out = crate::extract::extract_document_bytes(ext, bytes, cancel)
            .map_err(|_| ApiError::internal("Document extraction worker failed."))?;
        match out.status {
            ExtractionStatus::Ok | ExtractionStatus::Empty => Ok(ExtractedDocument {
                text: out.text,
                part_label: out.part_label,
                complete: out.complete,
                excerpt_truncated: out.excerpt_truncated,
                status_note: (!out.detail.is_empty()).then_some(out.detail),
            }),
            _ => Err(ApiError::internal(out.detail)),
        }
    }

    fn inspect_archive(
        &self,
        path: &Path,
        read_only: bool,
        cancel: &AtomicBool,
    ) -> Result<ArchiveListingInfo, ApiError> {
        let mut item = checked::item(path, GENERIC_READ, false)
            .map_err(|_| ApiError::permission_denied("Archive could not be opened safely."))?;
        if item.stamp.directory {
            return Err(ApiError::invalid_argument(
                "Expected an archive file, not a folder.",
            ));
        }
        if item.stamp.size == 0 || item.stamp.size >= MAX_ARCHIVE_BYTES {
            return Err(ApiError::new(
                ApiErrorCode::LimitExceeded,
                "Archive size must be between 1 byte and 4 GiB.",
            ));
        }
        checked::unique(&item.file).map_err(|_| {
            ApiError::permission_denied("Hard-linked archives are skipped for root containment.")
        })?;
        let listing = crate::extract::inspect_archive_file(
            &mut item.file,
            item.stamp.size,
            read_only,
            cancel,
        )
        .map_err(|_| ApiError::internal("Archive inspection failed or was rejected."))?;
        Ok(ArchiveListingInfo {
            read_only: listing.read_only,
            entry_count: listing.entry_count,
            members: listing
                .members
                .into_iter()
                .map(|m| ArchiveMemberInfo {
                    ordinal: m.ordinal,
                    name: m.name,
                    compressed_size: m.compressed_size,
                    uncompressed_size: m.uncompressed_size,
                    crc32: m.crc32,
                    method: m.method,
                    is_dir: m.is_dir,
                    is_symlink_or_special: m.is_symlink_or_special,
                    unsupported_reason: m.unsupported_reason,
                })
                .collect(),
            warnings: listing.warnings,
            complete: listing.complete,
        })
    }

    fn read_tags(&self) -> Result<TagCatalog, ApiError> {
        collections::access_tags_read_only()
            .map_err(|_| ApiError::internal("Could not read local tags."))
    }

    fn is_private_data(&self, path: &Path) -> bool {
        // `in_private_data` also refuses the folders above, such as `C:\`. That
        // is right for a `--root`, but here it would hide a whole drive. No
        // real item is named `?`, so only what is inside is left.
        // Fail closed if FFinder's private data directory cannot be resolved.
        checked::in_private_data(&path.join("?")).unwrap_or(true)
    }
}

/// Entry point for `ffinder mcp ...`. Diagnostics and `--help` write strictly
/// to `stderr` so `stdout` carries only newline-delimited JSON-RPC messages.
pub fn run_mcp_role(args: &[String]) -> i32 {
    let cfg = match parse_mcp_args(args) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("ffinder mcp: {err}");
            eprintln!("{USAGE}");
            return 2;
        }
    };
    if cfg.show_help {
        eprintln!("{USAGE}");
        return 0;
    }
    let mut allowed_roots = Vec::with_capacity(cfg.raw_roots.len());
    for raw in &cfg.raw_roots {
        match validate_mcp_root(raw) {
            Ok(clean) => allowed_roots.push(clean),
            Err(err) => {
                eprintln!("ffinder mcp: invalid --root: {err}");
                return 2;
            }
        }
    }
    let client = match NamedPipeIndexClient::connect(cfg.pipe_segment.as_deref()) {
        Ok(c) => c,
        Err(err) => {
            eprintln!("ffinder mcp: {err}");
            return 2;
        }
    };
    let policy = ApiPolicy {
        allowed_roots,
        allow_content: cfg.allow_content,
        allow_archives: cfg.allow_archives,
        allow_tags: cfg.allow_tags,
        ..ApiPolicy::default()
    };
    let mut api = ReadOnlyApi::new(client, WindowsLocalToolHost, policy);
    let stdin = io::stdin();
    let stdout = io::stdout();
    match ffinder_mcp::serve_stdio(
        BufReader::new(stdin.lock()),
        stdout.lock(),
        &mut api,
        crate::VERSION,
    ) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("ffinder mcp: stdio error: {err}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_private_data_is_hidden_and_not_the_drive_that_holds_it() {
        let host = WindowsLocalToolHost;
        let data = dirs::data_local_dir().unwrap();
        for hidden in [data.join("FFinder"), data.join(r"ffinder\x.db")] {
            assert!(host.is_private_data(&hidden), "{hidden:?}");
        }
        for shown in data.ancestors() {
            assert!(!host.is_private_data(shown), "{shown:?}");
        }
        assert!(!host.is_private_data(&data.join("FFinder2")));
    }
}
