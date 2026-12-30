use serde_json::{json, Value};
use weft_core::{InMemoryStore, WeftService};
use weft_mcp::McpServer;

fn call_tool(server: &mut McpServer<InMemoryStore>, id: i64, name: &str, args: Value) -> Value {
    let req = json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": "tools/call",
        "params": {
            "name": name,
            "arguments": args
        }
    });
    let resp = server
        .handle_line(&req.to_string())
        .expect("tools/call must return a response");
    assert!(resp.get("error").is_none(), "unexpected JSON-RPC error: {resp}");
    let text = resp["result"]["content"][0]["text"]
        .as_str()
        .expect("tool response text");
    assert_ne!(
        resp["result"].get("isError").and_then(Value::as_bool),
        Some(true),
        "tool {name} returned error: {text}"
    );
    serde_json::from_str(text).expect("tool output should be JSON")
}

#[test]
fn mcp_initialize_and_stdio_roundtrip() {
    let mut service = WeftService::new(InMemoryStore::new()).expect("service");
    service.set_local_profile("Alex".to_string()).expect("profile");
    let mut server = McpServer::new(service);

    let init = server
        .handle_line(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#)
        .expect("initialize response");
    assert_eq!(init["result"]["serverInfo"]["name"], "weft-mcp");

    let notif = server
        .handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert!(notif.is_none(), "notifications must not produce a response");

    let tools = server
        .handle_line(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
        .expect("tools/list response");
    let tool_names: Vec<&str> = tools["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|t| t["name"].as_str())
        .collect();
    assert!(tool_names.contains(&"list_documents"));
    assert!(tool_names.contains(&"search_documents"));
    assert!(tool_names.contains(&"add_section"));
}

#[test]
fn mcp_document_and_section_crud_and_search() {
    let mut service = WeftService::new(InMemoryStore::new()).expect("service");
    service.set_local_profile("Alex".to_string()).expect("profile");
    let mut server = McpServer::new(service);

    let created = call_tool(&mut server, 1, "create_document", json!({ "title": "Project Plan" }));
    let doc_id = created["doc_id"].as_str().unwrap().to_string();

    let sec1 = call_tool(
        &mut server,
        2,
        "add_section",
        json!({ "doc_id": doc_id, "title": "Goals", "body": "Ship MCP support" }),
    );
    let sec1_id = sec1["node_id"].as_str().unwrap().to_string();

    let sec2 = call_tool(
        &mut server,
        3,
        "add_section",
        json!({ "doc_id": doc_id, "title": "Tasks", "body": "Write tests" }),
    );
    let sec2_id = sec2["node_id"].as_str().unwrap().to_string();

    call_tool(
        &mut server,
        4,
        "edit_section",
        json!({ "doc_id": doc_id, "node_id": sec2_id, "body": "Write comprehensive MCP tests" }),
    );

    let search = call_tool(&mut server, 5, "search_documents", json!({ "query": "comprehensive" }));
    assert_eq!(search["matches"].as_array().unwrap().len(), 1);
    assert_eq!(search["matches"][0]["node_id"], sec2_id);

    call_tool(
        &mut server,
        6,
        "move_section",
        json!({ "doc_id": doc_id, "node_id": sec2_id, "new_parent": sec1_id }),
    );

    let doc = call_tool(&mut server, 7, "get_document", json!({ "doc_id": doc_id }));
    let sections = doc["sections"].as_array().unwrap();
    assert_eq!(sections.len(), 2);

    let sec1_view = call_tool(&mut server, 8, "get_section", json!({ "doc_id": doc_id, "node_id": sec1_id }));
    assert_eq!(sec1_view["children"].as_array().unwrap().len(), 1);

    let res_list = server
        .handle_line(r#"{"jsonrpc":"2.0","id":9,"method":"resources/list"}"#)
        .unwrap();
    assert_eq!(res_list["result"]["resources"].as_array().unwrap().len(), 1);

    let res_read = server
        .handle_line(&json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "resources/read",
            "params": { "uri": format!("weft://documents/{doc_id}") }
        }).to_string())
        .unwrap();
    assert!(res_read["result"]["contents"][0]["text"]
        .as_str()
        .unwrap()
        .contains("Project Plan"));

    call_tool(&mut server, 11, "delete_section", json!({ "doc_id": doc_id, "node_id": sec1_id }));
    let doc_after = call_tool(&mut server, 12, "get_document", json!({ "doc_id": doc_id }));
    assert_eq!(doc_after["sections"].as_array().unwrap().len(), 0);
}
