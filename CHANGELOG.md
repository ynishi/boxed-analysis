# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.1] - 2026-04-04

### Fixed

- `get_complexity` now works with subdirectory paths (e.g. `src`, `src/container`). Previously, codedash failed to find the git repository when given a subdirectory. The tool now always analyzes from the repository root and filters results by path prefix.

## [0.1.0] - 2026-04-04

### Added

- Initial release of boxed-analysis MCP server.
- Container session management: `session_start`, `session_stop`, `session_list`.
- General command execution: `exec`.
- Typed analysis tools: `get_complexity`, `list_symbols`, `text_stats`, `diff_summary`, `git_log`, `search_excluding`.
- Docker container sandbox with read-only project mount, network isolation, memory/CPU limits, and no-new-privileges.
- Embedded Dockerfile with hash-based image tagging and auto-build.
- Container image includes: codedash, tree-sitter (Rust/TypeScript parsers), tokei, ripgrep, fd, bat, jq, git, Lua 5.4, MicroPython.
- CLI subcommands: `prune` (remove old images), `image-info` (print current image name).
- Typed error handling with `thiserror` (DockerError, SessionError).
- MIT/Apache-2.0 dual license.
