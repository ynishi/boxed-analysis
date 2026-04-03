use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ExecRequest {
    /// Session ID returned by session_start.
    pub session_id: String,

    /// Shell command to execute inside the container.
    pub command: String,

    /// Execution timeout in seconds (default: 30, max: 300).
    pub timeout: Option<u32>,

    /// Working directory inside the container (default: "/workspace").
    pub working_dir: Option<String>,
}
