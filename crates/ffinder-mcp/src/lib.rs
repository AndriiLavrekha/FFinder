#![forbid(unsafe_code)]
//! Synchronous newline-delimited JSON-RPC 2.0 `stdio` MCP server for FFinder
//! (ADR 0018). Strict read-only surface backed by [`ffinder_api::ReadOnlyApi`].

pub mod tools;

use ffinder_api::{ApiError, IndexClient, LocalToolHost, ReadOnlyApi};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::sync::atomic::AtomicBool;

pub const MAX_MCP_LINE_BYTES: usize = 256 * 1024;
pub const SUPPORTED_PROTOCOL_VERSIONS: &[&str] = &["2025-06-18", "2025-03-26", "2024-11-05"];
pub const DEFAULT_PROTOCOL_VERSION: &str = "2025-06-18";

const ERR_PARSE: i64 = -32700;
const ERR_INVALID_REQUEST: i64 = -32600;
const ERR_METHOD_NOT_FOUND: i64 = -32601;
const ERR_INVALID_PARAMS: i64 = -32602;

#[derive(Debug, Eq, PartialEq)]
pub enum LineRead {
    Eof,
    TooLong,
    InvalidUtf8,
    Line(String),
}

/// Reads at most `limit` bytes (excluding trailing `\r\n` or `\n`). When
/// exceeded, drains the rest of the line without buffering it in memory so
/// subsequent messages stay framed.
pub fn read_bounded_line<R: BufRead>(reader: &mut R, limit: usize) -> io::Result<LineRead> {
    let mut buf = Vec::new();
    let mut total = 0usize;
    let mut exceeded = false;
    let max_with_cr = limit.saturating_add(1);
    loop {
        let avail = reader.fill_buf()?;
        if avail.is_empty() {
            if total == 0 {
                return Ok(LineRead::Eof);
            }
            break;
        }
        if let Some(pos) = avail.iter().position(|&b| b == b'\n') {
            let chunk = &avail[..pos];
            total = total.saturating_add(chunk.len());
            if total <= max_with_cr && !exceeded {
                buf.extend_from_slice(chunk);
            } else {
                exceeded = true;
            }
            reader.consume(pos + 1);
            break;
        }
        let len = avail.len();
        total = total.saturating_add(len);
        if total <= max_with_cr && !exceeded {
            buf.extend_from_slice(avail);
        } else {
            exceeded = true;
            buf.clear();
        }
        reader.consume(len);
    }
    if buf.last() == Some(&b'\r') {
        buf.pop();
    }
    if exceeded || buf.len() > limit {
        return Ok(LineRead::TooLong);
    }
    match String::from_utf8(buf) {
        Ok(s) => Ok(LineRead::Line(s)),
        Err(_) => Ok(LineRead::InvalidUtf8),
    }
}

fn jsonrpc_result(id: Value, result: Value) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "result": result
    })
}

fn jsonrpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn tool_ok(payload: Value) -> Value {
    let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned());
    json!({
        "content": [{ "type": "text", "text": text }],
        "structuredContent": payload,
        "isError": false
    })
}

fn tool_err(err: &ApiError) -> Value {
    json!({
        "content": [{ "type": "text", "text": err.message }],
        "isError": true
    })
}

fn negotiate_protocol(params: Option<&Value>) -> &'static str {
    let requested = params
        .and_then(|p| p.get("protocolVersion"))
        .and_then(Value::as_str);
    if let Some(v) = requested
        && let Some(&matched) = SUPPORTED_PROTOCOL_VERSIONS.iter().find(|&&s| s == v)
    {
        return matched;
    }
    DEFAULT_PROTOCOL_VERSION
}

fn handle_tool_call<C: IndexClient, H: LocalToolHost>(
    id: Value,
    params: Option<&Value>,
    api: &mut ReadOnlyApi<C, H>,
) -> Value {
    let Some(obj) = params.and_then(Value::as_object) else {
        return jsonrpc_error(
            id,
            ERR_INVALID_PARAMS,
            "tools/call requires an object params.",
        );
    };
    let Some(name) = obj.get("name").and_then(Value::as_str) else {
        return jsonrpc_error(id, ERR_INVALID_PARAMS, "tools/call requires a string name.");
    };
    let args = obj
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| Value::Object(serde_json::Map::new()));
    let cancel = AtomicBool::new(false);

    let result = match name {
        "index_status" => match tools::parse_empty_args(&args) {
            Ok(()) => match api.index_status() {
                Ok(r) => tool_ok(serde_json::to_value(r).unwrap_or(Value::Null)),
                Err(e) => tool_err(&e),
            },
            Err(m) => return jsonrpc_error(id, ERR_INVALID_PARAMS, &m),
        },
        "list_roots" => match tools::parse_empty_args(&args) {
            Ok(()) => match api.list_roots() {
                Ok(r) => tool_ok(serde_json::to_value(r).unwrap_or(Value::Null)),
                Err(e) => tool_err(&e),
            },
            Err(m) => return jsonrpc_error(id, ERR_INVALID_PARAMS, &m),
        },
        "search_files" => match tools::parse_search_files(args) {
            Ok(req) => match api.search_files(req) {
                Ok(r) => tool_ok(serde_json::to_value(r).unwrap_or(Value::Null)),
                Err(e) => tool_err(&e),
            },
            Err(m) => return jsonrpc_error(id, ERR_INVALID_PARAMS, &m),
        },
        "search_content" => {
            if !api.policy().allow_content {
                tool_err(&ApiError::permission_denied(
                    "Tool is disabled or unavailable.",
                ))
            } else {
                match tools::parse_search_content(args) {
                    Ok(req) => match api.search_content(req, &cancel) {
                        Ok(r) => tool_ok(serde_json::to_value(r).unwrap_or(Value::Null)),
                        Err(e) => tool_err(&e),
                    },
                    Err(m) => return jsonrpc_error(id, ERR_INVALID_PARAMS, &m),
                }
            }
        }
        "inspect_archive" => {
            if !api.policy().allow_archives {
                tool_err(&ApiError::permission_denied(
                    "Tool is disabled or unavailable.",
                ))
            } else {
                match tools::parse_inspect_archive(args) {
                    Ok(req) => match api.inspect_archive(req, &cancel) {
                        Ok(r) => tool_ok(serde_json::to_value(r).unwrap_or(Value::Null)),
                        Err(e) => tool_err(&e),
                    },
                    Err(m) => return jsonrpc_error(id, ERR_INVALID_PARAMS, &m),
                }
            }
        }
        "list_tags" => {
            if !api.policy().allow_tags {
                tool_err(&ApiError::permission_denied(
                    "Tool is disabled or unavailable.",
                ))
            } else {
                match tools::parse_empty_args(&args) {
                    Ok(()) => match api.list_tags() {
                        Ok(r) => tool_ok(serde_json::to_value(r).unwrap_or(Value::Null)),
                        Err(e) => tool_err(&e),
                    },
                    Err(m) => return jsonrpc_error(id, ERR_INVALID_PARAMS, &m),
                }
            }
        }
        "search_by_tag" => {
            if !api.policy().allow_tags {
                tool_err(&ApiError::permission_denied(
                    "Tool is disabled or unavailable.",
                ))
            } else {
                match tools::parse_search_by_tag(args) {
                    Ok(req) => match api.search_by_tag(req) {
                        Ok(r) => tool_ok(serde_json::to_value(r).unwrap_or(Value::Null)),
                        Err(e) => tool_err(&e),
                    },
                    Err(m) => return jsonrpc_error(id, ERR_INVALID_PARAMS, &m),
                }
            }
        }
        _ => return jsonrpc_error(id, ERR_INVALID_PARAMS, "Unknown tool name."),
    };
    jsonrpc_result(id, result)
}

fn handle_message<C: IndexClient, H: LocalToolHost>(
    msg: Value,
    api: &mut ReadOnlyApi<C, H>,
    server_version: &str,
) -> Option<Value> {
    let Some(obj) = msg.as_object() else {
        return Some(jsonrpc_error(
            Value::Null,
            ERR_INVALID_REQUEST,
            "JSON-RPC message must be an object.",
        ));
    };
    let id_opt = obj.get("id").cloned();
    let is_jsonrpc2 = obj.get("jsonrpc").and_then(Value::as_str) == Some("2.0");
    let method_opt = obj.get("method").and_then(Value::as_str);
    if !is_jsonrpc2 || method_opt.is_none() {
        return id_opt.map_or_else(
            || {
                Some(jsonrpc_error(
                    Value::Null,
                    ERR_INVALID_REQUEST,
                    "Invalid JSON-RPC 2.0 request.",
                ))
            },
            |id| {
                Some(jsonrpc_error(
                    id,
                    ERR_INVALID_REQUEST,
                    "Invalid JSON-RPC 2.0 request.",
                ))
            },
        );
    }
    let method = method_opt.unwrap();
    let params = obj.get("params");

    // Notifications (no `id`) never emit a reply.
    let id = id_opt?;
    if !(id.is_string() || id.is_number()) {
        return Some(jsonrpc_error(
            Value::Null,
            ERR_INVALID_REQUEST,
            "JSON-RPC id must be a string or number.",
        ));
    }

    Some(match method {
        "initialize" => {
            let version = negotiate_protocol(params);
            jsonrpc_result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": {
                        "tools": {}
                    },
                    "serverInfo": {
                        "name": "ffinder",
                        "version": server_version
                    }
                }),
            )
        }
        "ping" => jsonrpc_result(id, json!({})),
        "tools/list" => jsonrpc_result(id, json!({ "tools": tools::list_tools(api.policy()) })),
        "tools/call" => handle_tool_call(id, params, api),
        _ => jsonrpc_error(id, ERR_METHOD_NOT_FOUND, "Method not found."),
    })
}

/// Runs the synchronous MCP `stdio` loop until EOF, flushing after every reply.
pub fn serve_stdio<R: BufRead, W: Write, C: IndexClient, H: LocalToolHost>(
    mut reader: R,
    mut writer: W,
    api: &mut ReadOnlyApi<C, H>,
    server_version: &str,
) -> io::Result<()> {
    let mut write_reply = |val: &Value| -> io::Result<()> {
        let mut line = serde_json::to_string(val).map_err(io::Error::other)?;
        line.push('\n');
        writer.write_all(line.as_bytes())?;
        writer.flush()
    };

    loop {
        match read_bounded_line(&mut reader, MAX_MCP_LINE_BYTES)? {
            LineRead::Eof => break,
            LineRead::TooLong => {
                write_reply(&jsonrpc_error(
                    Value::Null,
                    ERR_INVALID_REQUEST,
                    "Incoming MCP message exceeds 256 KiB limit.",
                ))?;
            }
            LineRead::InvalidUtf8 => {
                write_reply(&jsonrpc_error(
                    Value::Null,
                    ERR_PARSE,
                    "Incoming MCP message is not valid UTF-8.",
                ))?;
            }
            LineRead::Line(line) => {
                if line.trim().is_empty() {
                    continue;
                }
                let parsed = match serde_json::from_str::<Value>(&line) {
                    Ok(v) => v,
                    Err(_) => {
                        write_reply(&jsonrpc_error(Value::Null, ERR_PARSE, "Parse error."))?;
                        continue;
                    }
                };
                if let Some(reply) = handle_message(parsed, api, server_version) {
                    write_reply(&reply)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ffinder_api::{
        ApiErrorCode, ApiPolicy, ArchiveListingInfo, ArchiveMemberInfo, ExtractedDocument,
        IndexClient, LocalToolHost,
    };
    use ffinder_core_model::{ItemId, ItemKind, SnapshotGeneration};
    use ffinder_ipc::{
        CURRENT_PROTOCOL_VERSION, FolderRootStatus, IpcRequest, IpcResponse, ServiceHealth,
        StatusResponse, VolumeFreshness, VolumeStatus,
    };
    use ffinder_query_engine::SearchResultRow;
    use ffinder_user_profile::collections::FileStamp;
    use ffinder_user_profile::tags::{TagAction, TagCatalog};
    use std::fs::File;
    use std::io::Cursor;
    use std::path::Path;

    struct FakeIndex;
    impl IndexClient for FakeIndex {
        fn send(&mut self, req: IpcRequest) -> Result<IpcResponse, ApiError> {
            match req {
                IpcRequest::Negotiate { .. } => Ok(IpcResponse::Negotiated {
                    version: CURRENT_PROTOCOL_VERSION,
                }),
                IpcRequest::Status => Ok(IpcResponse::Status(StatusResponse {
                    health: ServiceHealth::Ready,
                    generation: Some(SnapshotGeneration::new(3)),
                    volumes: vec!["C:\\".into()],
                    volume_statuses: vec![VolumeStatus {
                        root: "C:\\".into(),
                        freshness: VolumeFreshness::Fresh,
                        dirty_reason: None,
                    }],
                    client_sid: "S-1-5-21-HIDDEN".into(),
                })),
                IpcRequest::FolderRoots => Ok(IpcResponse::FolderRoots {
                    roots: vec![FolderRootStatus::fresh("r1", r"C:\Proj")],
                }),
                IpcRequest::FolderExclusions { id, .. } => Ok(IpcResponse::FolderExclusions {
                    id,
                    exclusions: vec![],
                }),
                IpcRequest::Search(_) => Ok(IpcResponse::Search {
                    generation: SnapshotGeneration::new(3),
                    rows: vec![
                        SearchResultRow::new(ItemId::new(1), "C:/Proj/hello.rs").with_metadata(
                            ItemKind::File,
                            42,
                            20261230,
                        ),
                    ],
                    next_offset: None,
                    corrected: None,
                }),
                _ => Err(ApiError::new(ApiErrorCode::PermissionDenied, "denied")),
            }
        }
    }

    struct FakeHost;
    impl LocalToolHost for FakeHost {
        fn open_verified_file(
            &self,
            _path: &Path,
            _max: u64,
        ) -> Result<(File, FileStamp), ApiError> {
            let tmp =
                std::env::temp_dir().join(format!("ffinder-mcp-test-{}.txt", std::process::id()));
            std::fs::write(&tmp, b"needle inside file\n").unwrap();
            let f = File::open(&tmp).unwrap();
            let _ = std::fs::remove_file(&tmp);
            Ok((
                f,
                FileStamp {
                    volume: 1,
                    id: [1; 16],
                    created: 1,
                    modified: 1,
                    size: 19,
                    directory: false,
                },
            ))
        }
        fn extract_document(
            &self,
            _ext: &str,
            _bytes: &[u8],
            _cancel: &AtomicBool,
        ) -> Result<ExtractedDocument, ApiError> {
            Ok(ExtractedDocument {
                text: "doc needle".into(),
                part_label: "page 1".into(),
                complete: true,
                excerpt_truncated: false,
                status_note: None,
            })
        }
        fn inspect_archive(
            &self,
            _path: &Path,
            read_only: bool,
            _cancel: &AtomicBool,
        ) -> Result<ArchiveListingInfo, ApiError> {
            Ok(ArchiveListingInfo {
                read_only,
                entry_count: 1,
                members: vec![ArchiveMemberInfo {
                    ordinal: 0,
                    name: "a.txt".into(),
                    compressed_size: 4,
                    uncompressed_size: 4,
                    crc32: 0,
                    method: 0,
                    is_dir: false,
                    is_symlink_or_special: false,
                    unsupported_reason: None,
                }],
                warnings: vec![],
                complete: true,
            })
        }
        fn read_tags(&self) -> Result<TagCatalog, ApiError> {
            let cat = TagCatalog::default();
            let c = cat.edit(TagAction::CreateTag {
                name: "Ops".into(),
                color: None,
            });
            let cat = cat.apply(c, 1).unwrap();
            let a = cat.edit(TagAction::Assign {
                path: r"C:\Proj\hello.rs".into(),
                stamp: FileStamp {
                    volume: 1,
                    id: [2; 16],
                    created: 1,
                    modified: 1,
                    size: 42,
                    directory: false,
                },
                tag_id: cat.tags[0].id,
            });
            Ok(cat.apply(a, 2).unwrap())
        }
        fn is_private_data(&self, _path: &Path) -> bool {
            false
        }
    }

    fn run_lines(lines: &[&str], policy: ApiPolicy) -> Vec<Value> {
        let input = lines.join("\n") + "\n";
        let mut out = Vec::new();
        let mut api = ReadOnlyApi::new(FakeIndex, FakeHost, policy);
        serve_stdio(Cursor::new(input), &mut out, &mut api, "0.8.0-test").unwrap();
        String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect()
    }

    #[test]
    fn mcp_initialize_ping_and_eof_lifecycle() {
        let replies = run_lines(
            &[
                r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#,
                r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
                r#"{"jsonrpc":"2.0","id":2,"method":"ping"}"#,
            ],
            ApiPolicy::default(),
        );
        // Notification must NOT emit a reply.
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[0]["result"]["protocolVersion"], "2025-03-26");
        assert_eq!(replies[0]["result"]["serverInfo"]["name"], "ffinder");
        assert_eq!(replies[1]["id"], 2);
    }

    #[test]
    fn tools_list_omits_disabled_opt_in_tools_and_call_rejects_them() {
        let replies = run_lines(
            &[
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search_content","arguments":{"needle":"hi","paths":["C:\\Proj\\a.txt"]}}}"#,
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"inspect_archive","arguments":{"path":"C:\\Proj\\a.zip"}}}"#,
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"list_tags","arguments":{}}}"#,
            ],
            ApiPolicy::default(),
        );
        let names: Vec<&str> = replies[0]["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec!["index_status", "list_roots", "search_files"]);
        for reply in &replies[1..=3] {
            assert_eq!(reply["result"]["isError"], true);
        }
    }

    #[test]
    fn mcp_rejects_malformed_json_unknown_method_extra_fields_and_oversized_line() {
        let huge = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":9,\"x\":\"{}\"}}\n",
            "a".repeat(MAX_MCP_LINE_BYTES + 32)
        );
        // Exact-limit CRLF line is accepted (not rejected as TooLong).
        let pad = MAX_MCP_LINE_BYTES - r#"{"jsonrpc":"2.0","id":4,"method":"ping"}"#.len();
        let exact_crlf = format!(
            "{{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"ping\"}}{}\r\n",
            " ".repeat(pad)
        );
        let mut raw_bytes = format!(
            "{{bad json\n{{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"unknown/op\"}}\n{{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"tools/call\",\"params\":{{\"name\":\"search_files\",\"arguments\":{{\"query\":\"hi\",\"extra\":1}}}}}}\n{{\"jsonrpc\":\"2.0\",\"id\":true,\"method\":\"ping\"}}\n{{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{{\"name\":\"search_content\",\"arguments\":{{}}}}}}\n{huge}{exact_crlf}{{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}}\n"
        ).into_bytes();
        raw_bytes.extend_from_slice(b"\xff\xfe\n");
        let mut out = Vec::new();
        let mut api = ReadOnlyApi::new(FakeIndex, FakeHost, ApiPolicy::default());
        serve_stdio(Cursor::new(raw_bytes), &mut out, &mut api, "0.8.0-test").unwrap();
        let replies: Vec<Value> = String::from_utf8(out)
            .unwrap()
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert_eq!(replies.len(), 9);
        assert_eq!(replies[0]["error"]["code"], ERR_PARSE);
        assert_eq!(replies[1]["error"]["code"], ERR_METHOD_NOT_FOUND);
        assert_eq!(replies[2]["error"]["code"], ERR_INVALID_PARAMS);
        assert_eq!(replies[3]["error"]["code"], ERR_INVALID_REQUEST);
        // Disabled tool returns uniform isError before validating arguments.
        assert_eq!(replies[4]["result"]["isError"], true);
        assert_eq!(replies[5]["error"]["code"], ERR_INVALID_REQUEST);
        assert_eq!(replies[6]["id"], 4);
        assert_eq!(replies[7]["id"], 3);
        assert_eq!(replies[8]["error"]["code"], ERR_PARSE);
    }

    #[test]
    fn mcp_tools_call_round_trips_search_content_archive_and_tags() {
        let policy = ApiPolicy {
            allowed_roots: vec![r"C:\Proj".into()],
            allow_content: true,
            allow_archives: true,
            allow_tags: true,
            ..Default::default()
        };
        let replies = run_lines(
            &[
                r#"{"jsonrpc":"2.0","id":1,"method":"tools/list"}"#,
                r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"search_files","arguments":{"query":"hello"}}}"#,
                r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"search_content","arguments":{"needle":"needle","paths":["C:\\Proj\\hello.txt"]}}}"#,
                r#"{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"inspect_archive","arguments":{"path":"C:\\Proj\\a.zip"}}}"#,
                r#"{"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"search_by_tag","arguments":{"tag":"Ops"}}}"#,
            ],
            policy,
        );
        assert_eq!(replies[0]["result"]["tools"].as_array().unwrap().len(), 7);
        assert_eq!(replies[1]["result"]["isError"], false);
        assert_eq!(
            replies[1]["result"]["structuredContent"]["items"][0]["path"],
            r"C:\Proj\hello.rs"
        );
        assert_eq!(
            replies[2]["result"]["structuredContent"]["hits"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            replies[3]["result"]["structuredContent"]["members"][0]["name"],
            "a.txt"
        );
        assert_eq!(
            replies[4]["result"]["structuredContent"]["total_matched"],
            1
        );
    }
}
