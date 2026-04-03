# boxed-analysis

Container-sandboxed code analysis MCP server.

Runs analysis tools inside Docker containers with read-only project mounts, providing safe, isolated code inspection for LLM agents.

## Tools

| Tool | Description |
|------|-------------|
| `session_start` | Spawn a Docker container with the project mounted at `/workspace` (read-only) |
| `session_stop` | Stop a session and remove the container |
| `session_list` | List active sessions |
| `exec` | Execute a shell command inside a container |
| `list_symbols` | List functions, structs, enums, traits, impls in a file |
| `get_complexity` | Code complexity metrics (function line counts, nesting) |
| `text_stats` | Line/word counts with optional pattern matching |
| `git_log` | Git commit history |
| `diff_summary` | Git diff summary (changed files, insertions, deletions) |
| `search_excluding` | Search with exclusion filters (tests, comments, doc comments, strings) |

## Container environment

The Docker image (`boxed-analysis:default`) is auto-built on first use and includes:

- **codedash** -- Rust code metrics
- **tree-sitter** -- Symbol extraction (Rust, TypeScript, TSX grammars)
- **tokei** -- Lines of code statistics
- **ripgrep**, **fd**, **bat**, **jq**, **git**

## Installation

```sh
cargo install --path .
```

### Claude Code MCP config

```json
{
  "mcpServers": {
    "boxed-analysis": {
      "command": "boxed-analysis",
      "args": ["--stdio"]
    }
  }
}
```

## Usage

```
session_start(root: "/path/to/project")
  -> session_id

exec(session_id, command: "tokei /workspace")
exec(session_id, command: "rg 'TODO' /workspace/src")
list_symbols(session_id, file_path: "src/main.rs")
get_complexity(session_id, path: "src")

session_stop(session_id)
```

## Security

- Project is mounted **read-only** at `/workspace`
- Network is disabled (`--network none`)
- Memory limited to 1 GB, 2 CPUs, 100 PIDs
- `no-new-privileges` security option
- `/tmp` is a 256 MB tmpfs for intermediate files

## License

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or [MIT License](LICENSE-MIT) at your option.
