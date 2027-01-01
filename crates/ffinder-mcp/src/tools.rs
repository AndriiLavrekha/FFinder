//! MCP tool definitions, strict JSON schemas (`additionalProperties: false`),
//! and read-only annotations derived from [`ApiPolicy`].

use ffinder_api::{
    ApiPolicy, DEFAULT_ARCHIVE_LIMIT, DEFAULT_SEARCH_LIMIT, InspectArchiveRequest,
    MAX_ARCHIVE_ENTRIES_CEILING, MAX_CONTENT_CANDIDATES_CEILING, MAX_CONTENT_HITS_CEILING,
    MAX_NEEDLE_BYTES, MAX_SEARCH_LIMIT_CEILING, MAX_TAG_RESULT_LIMIT, SearchByTagRequest,
    SearchContentRequest, SearchFilesRequest,
};
use serde_json::{Value, json};

fn read_only_annotations(title: &str) -> Value {
    json!({
        "title": title,
        "readOnlyHint": true,
        "destructiveHint": false,
        "idempotentHint": true,
        "openWorldHint": false
    })
}

/// Returns ONLY tools enabled by `policy`. Disabled opt-in tools are omitted.
#[must_use]
pub fn list_tools(policy: &ApiPolicy) -> Vec<Value> {
    let mut tools = vec![
        json!({
            "name": "index_status",
            "description": "Read-only FFinder index health, snapshot generation, volume freshness, configured folder roots (filtered to scope), and active --root scope.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            },
            "annotations": read_only_annotations("Index status")
        }),
        json!({
            "name": "list_roots",
            "description": "List indexed folder roots and volumes overlapping the active --root scope.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            },
            "annotations": read_only_annotations("List indexed roots")
        }),
        json!({
            "name": "search_files",
            "description": "Fast read-only filename/path metadata search using FFinder's local index (supports ext:, type:, size:, modified:, path:, within:, quotes, and -exclude). within: needs a full folder path such as C:/Projects; path: matches part of a path. Never sends opened-file history. If stale_warning is set, the index is not complete: do not conclude that a file does not exist.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "Metadata search query."
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": policy.max_search_limit.clamp(1, MAX_SEARCH_LIMIT_CEILING),
                        "default": DEFAULT_SEARCH_LIMIT
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0
                    },
                    "sort": {
                        "type": "string",
                        "enum": ["name", "path", "size", "modified", "created", "kind", "relevance"]
                    },
                    "descending": {
                        "type": "boolean",
                        "default": false
                    }
                },
                "required": ["query"],
                "additionalProperties": false
            },
            "annotations": read_only_annotations("Search files")
        }),
    ];

    if policy.allow_content {
        tools.push(json!({
            "name": "search_content",
            "description": "Bounded read-only literal content search across explicit paths or a metadata query. Plain text streams UTF-8/UTF-16; supported documents run in FFinder's Low-IL worker. Read warnings: files can be missing while the index is not complete.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "needle": {
                        "type": "string",
                        "minLength": 1,
                        "maxLength": MAX_NEEDLE_BYTES,
                        "description": "Literal text to search for (1..=256 UTF-8 bytes)."
                    },
                    "case_sensitive": {
                        "type": "boolean",
                        "default": false
                    },
                    "paths": {
                        "type": "array",
                        "items": { "type": "string" },
                        "minItems": 1,
                        "maxItems": policy.max_content_candidates.clamp(1, MAX_CONTENT_CANDIDATES_CEILING)
                    },
                    "query": {
                        "type": "string",
                        "description": "Metadata query selecting files to scan (mutually exclusive with paths)."
                    },
                    "max_files": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": policy.max_content_candidates.clamp(1, MAX_CONTENT_CANDIDATES_CEILING)
                    },
                    "max_hits": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": policy.max_content_hits.clamp(1, MAX_CONTENT_HITS_CEILING)
                    }
                },
                "required": ["needle"],
                "additionalProperties": false
            },
            "annotations": read_only_annotations("Search file contents")
        }));
    }

    if policy.allow_archives {
        tools.push(json!({
            "name": "inspect_archive",
            "description": "Read-only single-disk ZIP/JAR member listing inside FFinder's Low-IL streaming worker. Never extracts files.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": {
                        "type": "string",
                        "description": "Absolute local path to a .zip or .jar archive."
                    },
                    "name_filter": {
                        "type": "string",
                        "description": "Optional case-insensitive literal substring filter for member names."
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": policy.max_archive_entries.clamp(1, MAX_ARCHIVE_ENTRIES_CEILING),
                        "default": DEFAULT_ARCHIVE_LIMIT.min(policy.max_archive_entries.clamp(1, MAX_ARCHIVE_ENTRIES_CEILING))
                    }
                },
                "required": ["path"],
                "additionalProperties": false
            },
            "annotations": read_only_annotations("Inspect archive")
        }));
    }

    if policy.allow_tags {
        tools.push(json!({
            "name": "list_tags",
            "description": "List local FFinder tags and binding counts visible inside the active --root scope.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            },
            "annotations": read_only_annotations("List tags")
        }));
        tools.push(json!({
            "name": "search_by_tag",
            "description": "List local file paths assigned to a tag name, strictly filtered to the active --root scope.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "tag": {
                        "type": "string",
                        "minLength": 1
                    },
                    "limit": {
                        "type": "integer",
                        "minimum": 1,
                        "maximum": MAX_TAG_RESULT_LIMIT,
                        "default": DEFAULT_SEARCH_LIMIT
                    },
                    "offset": {
                        "type": "integer",
                        "minimum": 0,
                        "default": 0
                    }
                },
                "required": ["tag"],
                "additionalProperties": false
            },
            "annotations": read_only_annotations("Search by tag")
        }));
    }

    tools
}

pub(crate) fn parse_empty_args(args: &Value) -> Result<(), String> {
    let obj = args
        .as_object()
        .ok_or_else(|| "arguments must be a JSON object.".to_owned())?;
    if !obj.is_empty() {
        return Err("Unexpected argument for tool taking no parameters.".into());
    }
    Ok(())
}

pub(crate) fn parse_search_files(args: Value) -> Result<SearchFilesRequest, String> {
    serde_json::from_value(args).map_err(|_| "Invalid arguments for search_files.".to_owned())
}

pub(crate) fn parse_search_content(args: Value) -> Result<SearchContentRequest, String> {
    serde_json::from_value(args).map_err(|_| "Invalid arguments for search_content.".to_owned())
}

pub(crate) fn parse_inspect_archive(args: Value) -> Result<InspectArchiveRequest, String> {
    serde_json::from_value(args).map_err(|_| "Invalid arguments for inspect_archive.".to_owned())
}

pub(crate) fn parse_search_by_tag(args: Value) -> Result<SearchByTagRequest, String> {
    serde_json::from_value(args).map_err(|_| "Invalid arguments for search_by_tag.".to_owned())
}
