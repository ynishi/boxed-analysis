//! E2E tests for boxed-analysis via MCP protocol.
//!
//! These tests require Docker to be running. Run with:
//!   cargo test --test e2e -- --ignored

use rmcp::{
    model::{CallToolRequestParams, ClientInfo},
    ClientHandler, ServiceExt,
};

#[derive(Debug, Clone, Default)]
struct TestClient;

impl ClientHandler for TestClient {
    fn get_info(&self) -> ClientInfo {
        ClientInfo::default()
    }
}

/// Extract text content from a CallToolResult.
fn extract_text(result: &rmcp::model::CallToolResult) -> &str {
    result
        .content
        .first()
        .and_then(|c| c.raw.as_text())
        .map(|t| t.text.as_str())
        .expect("expected text content")
}

/// Helper: call a tool with JSON arguments.
async fn call_tool(
    client: &rmcp::service::RunningService<rmcp::RoleClient, TestClient>,
    name: &str,
    args: serde_json::Value,
) -> rmcp::model::CallToolResult {
    client
        .call_tool(CallToolRequestParams {
            meta: None,
            name: name.to_string().into(),
            arguments: Some(args.as_object().unwrap().clone()),
            task: None,
        })
        .await
        .expect(&format!("call_tool({name}) failed"))
}

// =========================================================================
// Tests
// =========================================================================

/// List tools to verify the server exposes all expected tools.
#[tokio::test]
#[ignore = "requires Docker"]
async fn list_tools() -> anyhow::Result<()> {
    let (server_t, client_t) = tokio::io::duplex(65536);

    let server = boxed_analysis::interface::mcp::AnalysisServer::new_for_test()?;
    let server_handle = tokio::spawn(async move {
        server.serve(server_t).await?.waiting().await?;
        anyhow::Ok(())
    });

    let client = TestClient.serve(client_t).await?;

    let tools = client.list_tools(Default::default()).await?;
    let mut names: Vec<&str> = tools.tools.iter().map(|t| t.name.as_ref()).collect();
    names.sort();

    insta::assert_json_snapshot!("list_tools", names);

    client.cancel().await?;
    server_handle.await??;
    Ok(())
}

/// Full lifecycle: session_start → exec → session_stop.
#[tokio::test]
#[ignore = "requires Docker"]
async fn session_lifecycle() -> anyhow::Result<()> {
    let (server_t, client_t) = tokio::io::duplex(65536);

    let server = boxed_analysis::interface::mcp::AnalysisServer::new_for_test()?;
    let server_handle = tokio::spawn(async move {
        server.serve(server_t).await?.waiting().await?;
        anyhow::Ok(())
    });

    let client = TestClient.serve(client_t).await?;

    // --- session_start ---
    let start_result = call_tool(
        &client,
        "session_start",
        serde_json::json!({
            "root": env!("CARGO_MANIFEST_DIR")
        }),
    )
    .await;
    let start_text = extract_text(&start_result);
    assert!(
        start_text.contains("Session started."),
        "unexpected: {start_text}"
    );

    // Extract session_id
    let session_id = start_text
        .lines()
        .find(|l| l.contains("session_id:"))
        .and_then(|l| l.split("session_id:").nth(1))
        .map(|s| s.trim())
        .expect("session_id not found in response");

    // --- exec: echo ---
    let exec_result = call_tool(
        &client,
        "exec",
        serde_json::json!({
            "session_id": session_id,
            "command": "echo hello-boxed"
        }),
    )
    .await;
    let exec_text = extract_text(&exec_result);
    assert!(exec_text.contains("hello-boxed"), "unexpected: {exec_text}");

    // --- exec: ls /workspace (read-only mount verification) ---
    let ls_result = call_tool(
        &client,
        "exec",
        serde_json::json!({
            "session_id": session_id,
            "command": "ls /workspace/Cargo.toml"
        }),
    )
    .await;
    let ls_text = extract_text(&ls_result);
    assert!(
        ls_text.contains("Cargo.toml"),
        "project root should be mounted: {ls_text}"
    );

    // --- exec: write rejection ---
    let write_result = call_tool(
        &client,
        "exec",
        serde_json::json!({
            "session_id": session_id,
            "command": "touch /workspace/should-fail 2>&1; echo exit:$?"
        }),
    )
    .await;
    let write_text = extract_text(&write_result);
    assert!(
        write_text.contains("Read-only file system") || write_text.contains("exit:1"),
        "write should be rejected: {write_text}"
    );

    // --- session_list ---
    let list_result = call_tool(&client, "session_list", serde_json::json!({})).await;
    let list_text = extract_text(&list_result);
    assert!(
        list_text.contains(session_id),
        "session should be listed: {list_text}"
    );

    // --- session_stop ---
    let stop_result = call_tool(
        &client,
        "session_stop",
        serde_json::json!({ "session_id": session_id }),
    )
    .await;
    let stop_text = extract_text(&stop_result);
    assert!(stop_text.contains("stopped"), "unexpected: {stop_text}");

    // --- session_list after stop ---
    let list_after = call_tool(&client, "session_list", serde_json::json!({})).await;
    let list_after_text = extract_text(&list_after);
    assert!(
        list_after_text.contains("No active sessions"),
        "session should be gone: {list_after_text}"
    );

    client.cancel().await?;
    server_handle.await??;
    Ok(())
}

/// Verify all container tools are available (rg, git, jq, etc).
#[tokio::test]
#[ignore = "requires Docker"]
async fn container_tools_available() -> anyhow::Result<()> {
    let (server_t, client_t) = tokio::io::duplex(65536);

    let server = boxed_analysis::interface::mcp::AnalysisServer::new_for_test()?;
    let server_handle = tokio::spawn(async move {
        server.serve(server_t).await?.waiting().await?;
        anyhow::Ok(())
    });

    let client = TestClient.serve(client_t).await?;

    let start = call_tool(
        &client,
        "session_start",
        serde_json::json!({ "root": env!("CARGO_MANIFEST_DIR") }),
    )
    .await;
    let sid = extract_text(&start)
        .lines()
        .find(|l| l.contains("session_id:"))
        .and_then(|l| l.split("session_id:").nth(1))
        .map(|s| s.trim().to_string())
        .unwrap();

    // Check all tools
    let versions = call_tool(
        &client,
        "exec",
        serde_json::json!({
            "session_id": sid,
            "command": "rg --version | head -1 && git --version && jq --version && tokei --version | head -1 && fd --version && bat --version | head -1"
        }),
    )
    .await;
    let versions_text = extract_text(&versions);
    assert!(versions_text.contains("ripgrep"), "rg missing");
    assert!(versions_text.contains("git version"), "git missing");
    assert!(versions_text.contains("jq-"), "jq missing");
    assert!(versions_text.contains("tokei"), "tokei missing");
    assert!(versions_text.contains("fd"), "fd missing");
    assert!(versions_text.contains("bat"), "bat missing");

    // Cleanup
    call_tool(
        &client,
        "session_stop",
        serde_json::json!({ "session_id": sid }),
    )
    .await;

    client.cancel().await?;
    server_handle.await??;
    Ok(())
}
