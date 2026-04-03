use std::path::PathBuf;

use rmcp::{
    handler::server::{tool::ToolCallContext, tool::ToolRouter},
    model::{
        CallToolRequestParams, CallToolResult, Implementation, ListToolsResult,
        PaginatedRequestParams, ProtocolVersion, ServerCapabilities, ServerInfo,
    },
    service::{RequestContext, RoleServer},
    transport::stdio,
    ErrorData as McpError, ServerHandler, ServiceExt,
};

use rmcp::{handler::server::wrapper::Parameters, tool, tool_router};

use crate::container::{ContainerManager, SessionError};
use crate::tools::exec::ExecRequest;
use crate::tools::session::{SessionStartRequest, SessionStopRequest};
use crate::tools::typed::{
    DiffSummaryRequest, GetComplexityRequest, GitLogRequest, ListSymbolsRequest,
    SearchExcludingRequest, TextStatsRequest,
};

// =============================================================================
// Public entry point
// =============================================================================

pub async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let server = AnalysisServer::new()?;
    let service = server.serve(stdio()).await?;
    service.waiting().await?;
    Ok(())
}

// =============================================================================
// MCP Server
// =============================================================================

#[derive(Clone)]
pub struct AnalysisServer {
    manager: ContainerManager,
    tool_router: ToolRouter<Self>,
}

impl AnalysisServer {
    fn new() -> Result<Self, SessionError> {
        let manager = ContainerManager::new()?;
        Ok(Self {
            manager,
            tool_router: Self::tool_router(),
        })
    }

    /// Constructor for integration tests.
    pub fn new_for_test() -> Result<Self, SessionError> {
        Self::new()
    }
}

impl AnalysisServer {
    /// Execute a command in a session and format the output as CallToolResult.
    async fn run_exec(&self, session_id: &str, command: &str) -> Result<CallToolResult, McpError> {
        let output = self
            .manager
            .exec(session_id, command, None)
            .await
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;

        let mut result = String::new();

        if !output.stdout.is_empty() {
            result.push_str(&output.stdout);
        }

        if !output.stderr.is_empty() {
            if !result.is_empty() {
                result.push('\n');
            }
            result.push_str("[stderr]\n");
            result.push_str(&output.stderr);
        }

        if output.exit_code != 0 {
            result.push_str(&format!("\n[exit_code: {}]", output.exit_code));
        }

        if result.is_empty() {
            result.push_str("(no output)");
        }

        Ok(CallToolResult::success(vec![rmcp::model::Content::text(
            result,
        )]))
    }
}

// =============================================================================
// Tool definitions
// =============================================================================

#[tool_router]
impl AnalysisServer {
    #[tool(
        name = "session_start",
        description = "Start a new container session. Spawns a Docker container with the project root mounted read-only. Returns session_id for subsequent tool calls.",
        annotations(
            read_only_hint = false,
            destructive_hint = false,
            idempotent_hint = false,
            open_world_hint = true
        )
    )]
    async fn session_start(
        &self,
        Parameters(req): Parameters<SessionStartRequest>,
    ) -> Result<CallToolResult, McpError> {
        let root = PathBuf::from(&req.root);
        let engine = req.engine.as_deref();

        let info = self
            .manager
            .session_start(&root, engine)
            .await
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;

        let msg = format!(
            "Session started.\n- session_id: {}\n- container_id: {}\n- engine: {}\n- root: {}",
            info.session_id,
            info.container_id,
            info.engine,
            info.root.display()
        );

        Ok(CallToolResult::success(vec![rmcp::model::Content::text(
            msg,
        )]))
    }

    #[tool(
        name = "session_stop",
        description = "Stop a container session and remove the container.",
        annotations(
            read_only_hint = false,
            destructive_hint = true,
            idempotent_hint = true,
            open_world_hint = true
        )
    )]
    async fn session_stop(
        &self,
        Parameters(req): Parameters<SessionStopRequest>,
    ) -> Result<CallToolResult, McpError> {
        self.manager
            .session_stop(&req.session_id)
            .await
            .map_err(|e| McpError::internal_error(e.to_string(), None))?;

        Ok(CallToolResult::success(vec![rmcp::model::Content::text(
            format!("Session {} stopped.", req.session_id),
        )]))
    }

    #[tool(
        name = "session_list",
        description = "List all active container sessions.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn session_list(&self) -> Result<CallToolResult, McpError> {
        let sessions = self.manager.session_list().await;

        if sessions.is_empty() {
            return Ok(CallToolResult::success(vec![rmcp::model::Content::text(
                "No active sessions.",
            )]));
        }

        let mut lines = Vec::new();
        for s in &sessions {
            lines.push(format!(
                "- session_id: {}\n  container_id: {}\n  engine: {}\n  root: {}\n  uptime: {}s",
                s.session_id,
                s.container_id,
                s.engine,
                s.root.display(),
                s.created_at.elapsed().as_secs()
            ));
        }

        Ok(CallToolResult::success(vec![rmcp::model::Content::text(
            lines.join("\n"),
        )]))
    }

    #[tool(
        name = "exec",
        description = "Execute a shell command inside a container session. The project root is mounted at /workspace (read-only). Use /tmp for intermediate files.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn exec(
        &self,
        Parameters(req): Parameters<ExecRequest>,
    ) -> Result<CallToolResult, McpError> {
        if req.working_dir.is_some() {
            // working_dir specified: use manager.exec directly
            let output = self
                .manager
                .exec(&req.session_id, &req.command, req.working_dir.as_deref())
                .await
                .map_err(|e| McpError::internal_error(e.to_string(), None))?;

            let mut result = String::new();
            if !output.stdout.is_empty() {
                result.push_str(&output.stdout);
            }
            if !output.stderr.is_empty() {
                if !result.is_empty() {
                    result.push('\n');
                }
                result.push_str("[stderr]\n");
                result.push_str(&output.stderr);
            }
            if output.exit_code != 0 {
                result.push_str(&format!("\n[exit_code: {}]", output.exit_code));
            }
            if result.is_empty() {
                result.push_str("(no output)");
            }
            Ok(CallToolResult::success(vec![rmcp::model::Content::text(
                result,
            )]))
        } else {
            self.run_exec(&req.session_id, &req.command).await
        }
    }

    // =========================================================================
    // Typed tools (Tier 1) — exec syntactic sugar
    // =========================================================================

    #[tool(
        name = "list_symbols",
        description = "List symbols (functions, structs, enums, traits, impls) in a file. Uses ripgrep pattern matching.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn list_symbols(
        &self,
        Parameters(req): Parameters<ListSymbolsRequest>,
    ) -> Result<CallToolResult, McpError> {
        // Build rg pattern for Rust symbol definitions
        let kinds: Vec<&str> = if let Some(ref filter) = req.kind_filter {
            filter.iter().map(|s| s.as_str()).collect()
        } else {
            vec![
                "fn", "struct", "enum", "trait", "impl", "macro", "const", "static", "type", "mod",
            ]
        };

        let mut patterns = Vec::new();
        for kind in &kinds {
            match *kind {
                "fn" => patterns.push(r"^\s*(pub(\(.*?\))?\s+)?(async\s+)?(unsafe\s+)?fn\s+\w+"),
                "struct" => patterns.push(r"^\s*(pub(\(.*?\))?\s+)?struct\s+\w+"),
                "enum" => patterns.push(r"^\s*(pub(\(.*?\))?\s+)?enum\s+\w+"),
                "trait" => patterns.push(r"^\s*(pub(\(.*?\))?\s+)?trait\s+\w+"),
                "impl" => patterns.push(r"^\s*impl(<.*?>)?\s+"),
                "macro" => patterns.push(r"^\s*macro_rules!\s+\w+"),
                "const" => patterns.push(r"^\s*(pub(\(.*?\))?\s+)?const\s+\w+"),
                "static" => patterns.push(r"^\s*(pub(\(.*?\))?\s+)?static\s+\w+"),
                "type" | "type_alias" => patterns.push(r"^\s*(pub(\(.*?\))?\s+)?type\s+\w+"),
                "mod" => patterns.push(r"^\s*(pub(\(.*?\))?\s+)?mod\s+\w+"),
                _ => {}
            }
        }

        if patterns.is_empty() {
            return Ok(CallToolResult::success(vec![rmcp::model::Content::text(
                "No valid kind_filter specified.",
            )]));
        }

        let combined = patterns.join("|");
        let mut cmd = format!("rg -n '{}' /workspace/{}", combined, req.file_path);

        if req.public_only.unwrap_or(false) {
            cmd = format!(
                "rg -n '{}' /workspace/{} | grep -E '^[0-9]+:\\s*pub'",
                combined, req.file_path
            );
        }

        self.run_exec(&req.session_id, &cmd).await
    }

    #[tool(
        name = "get_complexity",
        description = "Get code complexity metrics for a file or directory. Reports function line counts and nesting.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn get_complexity(
        &self,
        Parameters(req): Parameters<GetComplexityRequest>,
    ) -> Result<CallToolResult, McpError> {
        let top_n = req.top_n.unwrap_or(20);
        let sort_by = req.sort_by.as_deref().unwrap_or("cyclomatic");

        let cmd = format!(
            r#"cd /workspace && codedash analyze . -t 0 -o json 2>/dev/null | jq -r --argjson top_n {top_n} --arg path '{path}' '
  [.entries[] | select(.kind == "function" or .kind == "method") | select(if $path == "." then true else (.file | startswith($path)) end)]
  | sort_by(.{sort_by})
  | reverse
  | .[:$top_n][]
  | "  \(.full_name)\n    file: \(.file):\(.start_line)-\(.end_line)\n    lines: \(.lines)  cyclomatic: \(.cyclomatic)  depth: \(.depth)  params: \(.params)\n"
' 2>&1 || (echo "codedash failed, falling back to tokei:" && tokei /workspace/{path} --sort lines 2>/dev/null)"#,
            path = req.path,
            top_n = top_n,
            sort_by = sort_by
        );

        self.run_exec(&req.session_id, &cmd).await
    }

    #[tool(
        name = "text_stats",
        description = "Get line counts, word counts, and optional pattern occurrence counts for multiple files.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn text_stats(
        &self,
        Parameters(req): Parameters<TextStatsRequest>,
    ) -> Result<CallToolResult, McpError> {
        let paths: Vec<String> = req
            .paths
            .iter()
            .map(|p| format!("/workspace/{p}"))
            .collect();
        let paths_str = paths.join(" ");

        let mut cmd = format!("wc -lwc {paths_str}");

        if let Some(ref pattern) = req.pattern {
            cmd = format!(
                "{cmd} && echo '' && echo '=== Pattern matches ===' && rg -c '{pattern}' {paths_str} 2>/dev/null"
            );
        }

        self.run_exec(&req.session_id, &cmd).await
    }

    #[tool(
        name = "diff_summary",
        description = "Get a summary of git diff: changed files, insertions, deletions.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn diff_summary(
        &self,
        Parameters(req): Parameters<DiffSummaryRequest>,
    ) -> Result<CallToolResult, McpError> {
        let spec = req.spec.as_deref().unwrap_or("HEAD");

        let cmd = if req.name_only.unwrap_or(false) {
            format!("cd /workspace && git diff --name-only {spec}")
        } else {
            format!("cd /workspace && git diff --stat {spec} && echo '---' && git diff {spec}")
        };

        self.run_exec(&req.session_id, &cmd).await
    }

    #[tool(
        name = "git_log",
        description = "Get git commit history.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn git_log(
        &self,
        Parameters(req): Parameters<GitLogRequest>,
    ) -> Result<CallToolResult, McpError> {
        let max_count = req.max_count.unwrap_or(20);

        let mut cmd = format!(
            "cd /workspace && git log --oneline --format='%h %ad %s' --date=short -n {max_count}"
        );

        if let Some(ref since) = req.since {
            cmd.push_str(&format!(" --since='{since}'"));
        }

        if let Some(ref range) = req.range {
            cmd.push_str(&format!(" {range}"));
        }

        if let Some(ref file_path) = req.file_path {
            cmd.push_str(&format!(" -- {file_path}"));
        }

        self.run_exec(&req.session_id, &cmd).await
    }

    #[tool(
        name = "search_excluding",
        description = "Search for a pattern in files, excluding matches inside test blocks, comments, doc comments, or string literals. Uses ripgrep with post-filtering.",
        annotations(
            read_only_hint = true,
            destructive_hint = false,
            idempotent_hint = true,
            open_world_hint = false
        )
    )]
    async fn search_excluding(
        &self,
        Parameters(req): Parameters<SearchExcludingRequest>,
    ) -> Result<CallToolResult, McpError> {
        let paths: Vec<String> = req
            .paths
            .iter()
            .map(|p| format!("/workspace/{p}"))
            .collect();
        let paths_str = paths.join(" ");
        let ctx = req.context_lines.unwrap_or(0);

        // Build rg command with context
        let mut cmd = "rg -n".to_string();
        if ctx > 0 {
            cmd.push_str(&format!(" -C {ctx}"));
        }
        cmd.push_str(&format!(" '{}' {paths_str}", req.pattern));

        // Post-filter excluded sections via grep -v
        for section in &req.exclude_sections {
            match section.as_str() {
                "test" => {
                    // Exclude lines within #[cfg(test)] blocks — approximate by filtering
                    cmd.push_str(" | grep -v '#\\[cfg(test)\\]'");
                    cmd.push_str(" | grep -v '#\\[test\\]'");
                }
                "comment" => {
                    cmd.push_str(" | grep -v '^[0-9]*-\\?[0-9]*:\\s*//'");
                }
                "doc" => {
                    cmd.push_str(" | grep -v '^[0-9]*-\\?[0-9]*:\\s*///'");
                }
                "string" => {
                    // Rough filter: skip lines where match is inside quotes
                    cmd.push_str(r#" | grep -v '"[^"]*'"#);
                }
                _ => {}
            }
        }

        self.run_exec(&req.session_id, &cmd).await
    }
}

// =============================================================================
// ServerHandler
// =============================================================================

impl ServerHandler for AnalysisServer {
    fn get_info(&self) -> ServerInfo {
        ServerInfo {
            protocol_version: ProtocolVersion::V_2025_03_26,
            capabilities: ServerCapabilities::builder().enable_tools().build(),
            server_info: Implementation {
                name: "boxed-analysis".to_string(),
                title: Some(
                    "Boxed Analysis — Container-Sandboxed Code Analysis".to_string(),
                ),
                description: Some(
                    "Execute code analysis tools inside isolated Docker containers with read-only project mounts."
                        .to_string(),
                ),
                version: env!("CARGO_PKG_VERSION").to_string(),
                icons: None,
                website_url: None,
            },
            instructions: Some(
                "Start with session_start(root) to spawn a container, then use exec() to run commands. All tools in the container see the project at /workspace (read-only). Use /tmp for intermediate files."
                    .to_string(),
            ),
        }
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult {
            tools: self.tool_router.list_all(),
            next_cursor: None,
            meta: None,
        })
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResult, McpError> {
        let tool_ctx = ToolCallContext::new(self, request, context);
        self.tool_router.call(tool_ctx).await
    }
}
