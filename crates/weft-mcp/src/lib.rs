//! Model Context Protocol (MCP) server for Weft documents.
//!
//! Exposes Weft documents, outlines, and sections over stdio JSON-RPC 2.0
//! so external AI clients (such as Claude Desktop or Cursor) can read,
//! search, create, edit, and organize Weft content.

use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;
use weft_core::{DocumentId, LocalStore, NodeId, ProjectedNode, ProjectedTree, WeftService};

const PROTOCOL_VERSION: &str = "2024-11-05";

/// A JSON-RPC 2.0 request or notification.
#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

/// A JSON-RPC 2.0 response.
#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
    code: i64,
    message: String,
}

impl JsonRpcResponse {
    fn ok(id: Value, result: Value) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        }
    }

    fn err(id: Value, code: i64, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
            }),
        }
    }
}

/// MCP server wrapping a [`WeftService`].
pub struct McpServer<S: LocalStore> {
    service: WeftService<S>,
}

impl<S: LocalStore> McpServer<S> {
    /// Creates a new MCP server backed by the given `WeftService`.
    pub fn new(service: WeftService<S>) -> Self {
        Self { service }
    }

    /// Runs the stdio JSON-RPC 2.0 loop until EOF.
    pub fn run_stdio<R: BufRead, W: Write>(&mut self, reader: R, mut writer: W) -> std::io::Result<()> {
        for line in reader.lines() {
            let line = line?;
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Some(response) = self.handle_line(trimmed) {
                let serialized = serde_json::to_string(&response)
                    .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
                writeln!(writer, "{serialized}")?;
                writer.flush()?;
            }
        }
        Ok(())
    }

    /// Processes a single JSON-RPC 2.0 line, returning `None` for notifications.
    pub fn handle_line(&mut self, line: &str) -> Option<Value> {
        let req: JsonRpcRequest = match serde_json::from_str(line) {
            Ok(req) => req,
            Err(err) => {
                return serde_json::to_value(JsonRpcResponse::err(
                    Value::Null,
                    -32700,
                    format!("Parse error: {err}"),
                ))
                .ok();
            }
        };

        // Notifications have no `id` and must not receive a response.
        let id = req.id?;

        let response = match req.method.as_str() {
            "initialize" => JsonRpcResponse::ok(
                id,
                json!({
                    "protocolVersion": PROTOCOL_VERSION,
                    "capabilities": {
                        "tools": {},
                        "resources": {}
                    },
                    "serverInfo": {
                        "name": "weft-mcp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            ),
            "ping" => JsonRpcResponse::ok(id, json!({})),
            "tools/list" => JsonRpcResponse::ok(id, json!({ "tools": tool_definitions() })),
            "tools/call" => self.handle_tool_call(id, &req.params),
            "resources/list" => self.handle_resources_list(id),
            "resources/read" => self.handle_resources_read(id, &req.params),
            other => JsonRpcResponse::err(id, -32601, format!("Method not found: {other}")),
        };

        serde_json::to_value(response).ok()
    }

    fn handle_resources_list(&mut self, id: Value) -> JsonRpcResponse {
        match self.service.list_documents() {
            Ok(docs) => {
                let resources: Vec<Value> = docs
                    .into_iter()
                    .map(|doc| {
                        json!({
                            "uri": format!("weft://documents/{}", doc.doc_id),
                            "name": doc.title,
                            "mimeType": "application/json"
                        })
                    })
                    .collect();
                JsonRpcResponse::ok(id, json!({ "resources": resources }))
            }
            Err(err) => JsonRpcResponse::err(id, -32603, err.to_string()),
        }
    }

    fn handle_resources_read(&mut self, id: Value, params: &Value) -> JsonRpcResponse {
        let Some(uri) = params.get("uri").and_then(Value::as_str) else {
            return JsonRpcResponse::err(id, -32602, "Missing required parameter: uri");
        };
        let Some(raw_id) = uri.strip_prefix("weft://documents/") else {
            return JsonRpcResponse::err(id, -32602, format!("Unsupported resource URI: {uri}"));
        };
        let doc_id = match parse_uuid(raw_id, "doc_id") {
            Ok(id_val) => DocumentId(id_val),
            Err(msg) => return JsonRpcResponse::err(id, -32602, msg),
        };

        match self.service.open_document(doc_id) {
            Ok(tree) => {
                let title = self
                    .service
                    .document_title(doc_id)
                    .unwrap_or_else(|_| "Untitled".to_string());
                let payload = json!({
                    "doc_id": doc_id.to_string(),
                    "title": title,
                    "sections": tree.nodes.values().map(node_to_json).collect::<Vec<_>>()
                });
                JsonRpcResponse::ok(
                    id,
                    json!({
                        "contents": [{
                            "uri": uri,
                            "mimeType": "application/json",
                            "text": serde_json::to_string_pretty(&payload).unwrap_or_default()
                        }]
                    }),
                )
            }
            Err(err) => JsonRpcResponse::err(id, -32603, err.to_string()),
        }
    }

    fn handle_tool_call(&mut self, id: Value, params: &Value) -> JsonRpcResponse {
        let Some(name) = params.get("name").and_then(Value::as_str) else {
            return JsonRpcResponse::err(id, -32602, "Missing required parameter: name");
        };
        let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));

        let result = match name {
            "list_documents" => self.tool_list_documents(),
            "get_document" => self.tool_get_document(&args),
            "get_section" => self.tool_get_section(&args),
            "search_documents" => self.tool_search_documents(&args),
            "create_document" => self.tool_create_document(&args),
            "add_section" => self.tool_add_section(&args),
            "edit_section" => self.tool_edit_section(&args),
            "move_section" => self.tool_move_section(&args),
            "delete_section" => self.tool_delete_section(&args),
            _ => Err(format!("Unknown tool: {name}")),
        };

        match result {
            Ok(value) => JsonRpcResponse::ok(
                id,
                json!({
                    "content": [{
                        "type": "text",
                        "text": serde_json::to_string_pretty(&value).unwrap_or_default()
                    }]
                }),
            ),
            Err(msg) => JsonRpcResponse::ok(
                id,
                json!({
                    "content": [{
                        "type": "text",
                        "text": msg
                    }],
                    "isError": true
                }),
            ),
        }
    }

    fn tool_list_documents(&mut self) -> Result<Value, String> {
        let docs = self.service.list_documents().map_err(|e| e.to_string())?;
        Ok(json!({
            "documents": docs.into_iter().map(|d| json!({
                "doc_id": d.doc_id.to_string(),
                "title": d.title,
                "review_state": d.review_state,
            })).collect::<Vec<_>>()
        }))
    }

    fn tool_get_document(&mut self, args: &Value) -> Result<Value, String> {
        let doc_id = DocumentId(req_uuid(args, "doc_id")?);
        let tree = self
            .service
            .open_document(doc_id)
            .map_err(|e| e.to_string())?;
        let title = self
            .service
            .document_title(doc_id)
            .unwrap_or_else(|_| "Untitled".to_string());
        Ok(json!({
            "doc_id": doc_id.to_string(),
            "title": title,
            "sections": tree.nodes.values().map(node_to_json).collect::<Vec<_>>()
        }))
    }

    fn tool_get_section(&mut self, args: &Value) -> Result<Value, String> {
        let doc_id = DocumentId(req_uuid(args, "doc_id")?);
        let node_id = NodeId(req_uuid(args, "node_id")?);
        let tree = self
            .service
            .open_document(doc_id)
            .map_err(|e| e.to_string())?;
        let node = tree
            .nodes
            .get(&node_id)
            .ok_or_else(|| format!("Section {node_id} not found in document {doc_id}"))?;
        let children: Vec<Value> = tree
            .nodes
            .values()
            .filter(|n| n.parent_id == Some(node_id))
            .map(|n| json!({ "node_id": n.id.to_string(), "title": n.title }))
            .collect();
        Ok(json!({
            "doc_id": doc_id.to_string(),
            "section": node_to_json(node),
            "children": children
        }))
    }

    fn tool_search_documents(&mut self, args: &Value) -> Result<Value, String> {
        let query = req_str(args, "query")?.trim().to_lowercase();
        if query.is_empty() {
            return Err("query must not be empty".to_string());
        }
        let filter_doc_id = opt_uuid(args, "doc_id")?.map(DocumentId);
        let docs = self.service.list_documents().map_err(|e| e.to_string())?;
        let mut matches = Vec::new();

        for doc in docs {
            if let Some(target) = filter_doc_id {
                if doc.doc_id != target {
                    continue;
                }
            }
            let Ok(tree) = self.service.open_document(doc.doc_id) else {
                continue;
            };
            collect_matches(doc.doc_id, &doc.title, &tree, &query, &mut matches);
        }

        Ok(json!({ "matches": matches }))
    }

    fn tool_create_document(&mut self, args: &Value) -> Result<Value, String> {
        let title = req_str(args, "title")?;
        let doc_id = self
            .service
            .create_document(title)
            .map_err(|e| e.to_string())?;
        self.service
            .flush_document(doc_id)
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "doc_id": doc_id.to_string(),
            "title": title
        }))
    }

    fn tool_add_section(&mut self, args: &Value) -> Result<Value, String> {
        let doc_id = DocumentId(req_uuid(args, "doc_id")?);
        let parent_id = opt_uuid(args, "parent_id")?.map(NodeId);
        let after_sibling = opt_uuid(args, "after_sibling")?.map(NodeId);
        let title = req_str(args, "title")?.to_string();
        let body = args
            .get("body")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        self.service
            .open_document(doc_id)
            .map_err(|e| e.to_string())?;
        let node_id = self
            .service
            .add_node(doc_id, parent_id, title.clone(), body, after_sibling)
            .map_err(|e| e.to_string())?;
        self.service
            .flush_document(doc_id)
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "doc_id": doc_id.to_string(),
            "node_id": node_id.to_string(),
            "title": title
        }))
    }

    fn tool_edit_section(&mut self, args: &Value) -> Result<Value, String> {
        let doc_id = DocumentId(req_uuid(args, "doc_id")?);
        let node_id = NodeId(req_uuid(args, "node_id")?);
        let new_title = args.get("title").and_then(Value::as_str);
        let new_body = args.get("body").and_then(Value::as_str);
        if new_title.is_none() && new_body.is_none() {
            return Err("Provide at least one of `title` or `body`".to_string());
        }

        self.service
            .open_document(doc_id)
            .map_err(|e| e.to_string())?;
        if let Some(title) = new_title {
            self.service
                .rename_node(doc_id, node_id, title.to_string())
                .map_err(|e| e.to_string())?;
        }
        if let Some(body) = new_body {
            self.service
                .edit_node_body(doc_id, node_id, body)
                .map_err(|e| e.to_string())?;
        }
        self.service
            .flush_document(doc_id)
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "doc_id": doc_id.to_string(),
            "node_id": node_id.to_string(),
            "updated": true
        }))
    }

    fn tool_move_section(&mut self, args: &Value) -> Result<Value, String> {
        let doc_id = DocumentId(req_uuid(args, "doc_id")?);
        let node_id = NodeId(req_uuid(args, "node_id")?);
        let new_parent = opt_uuid(args, "new_parent")?.map(NodeId);
        let after_sibling = opt_uuid(args, "after_sibling")?.map(NodeId);

        self.service
            .open_document(doc_id)
            .map_err(|e| e.to_string())?;
        self.service
            .move_node(doc_id, node_id, new_parent, after_sibling)
            .map_err(|e| e.to_string())?;
        self.service
            .flush_document(doc_id)
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "doc_id": doc_id.to_string(),
            "node_id": node_id.to_string(),
            "moved": true
        }))
    }

    fn tool_delete_section(&mut self, args: &Value) -> Result<Value, String> {
        let doc_id = DocumentId(req_uuid(args, "doc_id")?);
        let node_id = NodeId(req_uuid(args, "node_id")?);

        self.service
            .open_document(doc_id)
            .map_err(|e| e.to_string())?;
        self.service
            .delete_node_subtree(doc_id, node_id)
            .map_err(|e| e.to_string())?;
        self.service
            .flush_document(doc_id)
            .map_err(|e| e.to_string())?;
        Ok(json!({
            "doc_id": doc_id.to_string(),
            "node_id": node_id.to_string(),
            "deleted": true
        }))
    }
}

fn collect_matches(
    doc_id: DocumentId,
    doc_title: &str,
    tree: &ProjectedTree,
    query: &str,
    out: &mut Vec<Value>,
) {
    for node in tree.nodes.values() {
        let title_hit = node.title.to_lowercase().contains(query);
        let body_hit = node.body.to_lowercase().contains(query);
        if title_hit || body_hit {
            out.push(json!({
                "doc_id": doc_id.to_string(),
                "doc_title": doc_title,
                "node_id": node.id.to_string(),
                "title": node.title,
                "body_preview": preview_snippet(&node.body, 200),
            }));
        }
    }
}

fn preview_snippet(text: &str, max_chars: usize) -> String {
    let mut chars = text.chars();
    let snippet: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{snippet}…")
    } else {
        snippet
    }
}

fn node_to_json(node: &ProjectedNode) -> Value {
    json!({
        "node_id": node.id.to_string(),
        "parent_id": node.parent_id.map(|id| id.to_string()),
        "title": node.title,
        "body": node.body,
        "children": node.children.iter().map(|id| id.to_string()).collect::<Vec<_>>(),
    })
}

fn req_str<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("Missing required string parameter: {key}"))
}

fn parse_uuid(raw: &str, key: &str) -> Result<Uuid, String> {
    Uuid::parse_str(raw).map_err(|e| format!("Invalid UUID for {key}: {e}"))
}

fn req_uuid(args: &Value, key: &str) -> Result<Uuid, String> {
    parse_uuid(req_str(args, key)?, key)
}

fn opt_uuid(args: &Value, key: &str) -> Result<Option<Uuid>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => parse_uuid(s, key).map(Some),
        Some(_) => Err(format!("Parameter {key} must be a UUID string")),
    }
}

fn tool_definitions() -> Value {
    json!([
        {
            "name": "list_documents",
            "description": "List all Weft documents in the workspace.",
            "inputSchema": {
                "type": "object",
                "properties": {},
                "additionalProperties": false
            }
        },
        {
            "name": "get_document",
            "description": "Read a Weft document's full outline and section contents.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "doc_id": { "type": "string", "description": "Document UUID" }
                },
                "required": ["doc_id"]
            }
        },
        {
            "name": "get_section",
            "description": "Read a specific section and its immediate children.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "doc_id": { "type": "string", "description": "Document UUID" },
                    "node_id": { "type": "string", "description": "Section UUID" }
                },
                "required": ["doc_id", "node_id"]
            }
        },
        {
            "name": "search_documents",
            "description": "Search section titles and bodies across all documents or a single document.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Case-insensitive search query" },
                    "doc_id": { "type": "string", "description": "Optional document UUID to restrict search" }
                },
                "required": ["query"]
            }
        },
        {
            "name": "create_document",
            "description": "Create a new Weft document.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "title": { "type": "string", "description": "Document title" }
                },
                "required": ["title"]
            }
        },
        {
            "name": "add_section",
            "description": "Add a new section to a Weft document.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "doc_id": { "type": "string", "description": "Document UUID" },
                    "parent_id": { "type": "string", "description": "Optional parent section UUID (omit for top-level)" },
                    "after_sibling": { "type": "string", "description": "Optional sibling section UUID to insert after" },
                    "title": { "type": "string", "description": "Section title" },
                    "body": { "type": "string", "description": "Optional section body text" }
                },
                "required": ["doc_id", "title"]
            }
        },
        {
            "name": "edit_section",
            "description": "Update a section's title and/or body text.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "doc_id": { "type": "string", "description": "Document UUID" },
                    "node_id": { "type": "string", "description": "Section UUID" },
                    "title": { "type": "string", "description": "New section title" },
                    "body": { "type": "string", "description": "New section body text" }
                },
                "required": ["doc_id", "node_id"]
            }
        },
        {
            "name": "move_section",
            "description": "Move a section under a new parent (or to top-level) and optional sibling position.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "doc_id": { "type": "string", "description": "Document UUID" },
                    "node_id": { "type": "string", "description": "Section UUID to move" },
                    "new_parent": { "type": "string", "description": "New parent section UUID (omit for top-level)" },
                    "after_sibling": { "type": "string", "description": "Optional sibling section UUID to place after" }
                },
                "required": ["doc_id", "node_id"]
            }
        },
        {
            "name": "delete_section",
            "description": "Delete a section and its subtree from a document.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "doc_id": { "type": "string", "description": "Document UUID" },
                    "node_id": { "type": "string", "description": "Section UUID to delete" }
                },
                "required": ["doc_id", "node_id"]
            }
        }
    ])
}
