use schemars::JsonSchema;
use serde::Deserialize;

// =============================================================================
// list_symbols
// =============================================================================

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ListSymbolsRequest {
    /// Session ID returned by session_start.
    pub session_id: String,

    /// File path relative to the project root (e.g. "src/main.rs").
    pub file_path: String,

    /// Filter by symbol kind: "fn", "struct", "enum", "trait", "impl", "macro", "const", "type_alias", "mod".
    pub kind_filter: Option<Vec<String>>,

    /// Only show public symbols (default: false).
    pub public_only: Option<bool>,
}

// =============================================================================
// get_complexity
// =============================================================================

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GetComplexityRequest {
    /// Session ID returned by session_start.
    pub session_id: String,

    /// File or directory path relative to the project root.
    pub path: String,

    /// Return only top N entries sorted by complexity (default: 20).
    pub top_n: Option<u32>,

    /// Sort key: "cyclomatic", "lines", "depth" (default: "cyclomatic").
    pub sort_by: Option<String>,
}

// =============================================================================
// text_stats
// =============================================================================

#[derive(Debug, Deserialize, JsonSchema)]
pub struct TextStatsRequest {
    /// Session ID returned by session_start.
    pub session_id: String,

    /// File paths relative to the project root.
    pub paths: Vec<String>,

    /// Regex pattern to count occurrences of.
    pub pattern: Option<String>,
}

// =============================================================================
// diff_summary
// =============================================================================

#[derive(Debug, Deserialize, JsonSchema)]
pub struct DiffSummaryRequest {
    /// Session ID returned by session_start.
    pub session_id: String,

    /// Diff spec (default: "HEAD"). Examples: "main...HEAD", "abc123..def456".
    pub spec: Option<String>,

    /// Only show file names, not full diff (default: false).
    pub name_only: Option<bool>,
}

// =============================================================================
// git_log
// =============================================================================

#[derive(Debug, Deserialize, JsonSchema)]
pub struct GitLogRequest {
    /// Session ID returned by session_start.
    pub session_id: String,

    /// Maximum number of commits to return (default: 20).
    pub max_count: Option<u32>,

    /// Show only commits affecting this file path.
    pub file_path: Option<String>,

    /// Show commits since this date (e.g. "2026-04-01", "3 days ago").
    pub since: Option<String>,

    /// Commit range (e.g. "main..HEAD").
    pub range: Option<String>,
}

// =============================================================================
// search_excluding
// =============================================================================

#[derive(Debug, Deserialize, JsonSchema)]
pub struct SearchExcludingRequest {
    /// Session ID returned by session_start.
    pub session_id: String,

    /// File or directory paths relative to the project root.
    pub paths: Vec<String>,

    /// Regex pattern to search for.
    pub pattern: String,

    /// Sections to exclude from results: "test" (#[cfg(test)] blocks), "comment" (// line comments), "doc" (/// doc comments), "string" (string literals).
    pub exclude_sections: Vec<String>,

    /// Number of context lines around each match (default: 0).
    pub context_lines: Option<u32>,
}
