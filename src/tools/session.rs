use schemars::JsonSchema;
use serde::Deserialize;

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionStartRequest {
    /// Absolute path to the project root directory to mount read-only.
    pub root: String,

    /// Docker image to use as the analysis engine (default: "boxed-analysis:default").
    pub engine: Option<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SessionStopRequest {
    /// Session ID returned by session_start.
    pub session_id: String,
}
