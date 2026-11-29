# Chatarium

**A local-first desktop workstation for AI conversations.**

[![CI](https://github.com/sguzman/chatarium/actions/workflows/ci.yml/badge.svg)](https://github.com/sguzman/chatarium/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

Chatarium is a native Rust application for organizing AI-assisted work across projects and conversations. It keeps authored messages, received responses, and request history on the local machine, independent of transient network and interface state.

## Features

- **Project workspace** — persistent conversations, reusable project instructions, and a searchable session overview.
- **Durable history** — an append-only event journal with restart recovery and rebuildable conversation views.
- **Request visibility** — inspect observed delivery, streaming, completion, failure, and uncertain outcomes.
- **Local search and export** — find conversations and export provenance-bearing transcripts.
- **Tool integration** — inspect MCP requests and results through a local policy and audit layer.
- **Native interface** — an egui desktop application with dark and light themes.

## Getting started

The desktop is in development. Rust is pinned by [`rust-toolchain.toml`](rust-toolchain.toml); platform dependencies and optional integration requirements are described in the [development guide](docs/DEVELOPMENT.md).

From a repository checkout:

```sh
cargo run -p chatarium-desktop --bin chatarium-desktop
```

The local workspace can open without provider authentication. Live inference requires an eligible, authorized integration. Authenticated validation is currently paused, and ordinary hosted ChatGPT history synchronization is not an available production feature.

## Architecture

| Component | Responsibility |
| --- | --- |
| [Desktop](apps/desktop) | Native interface and workspace |
| [Core](crates/core) | Domain types and lifecycle state |
| [Store](crates/store) | Durable local journal and persistence |
| [Protocol](crates/protocol) | Typed protocol interpretation |
| [Tools](tools) | Development, validation, and import utilities |
| [Protocol corpus](protocol) | Versioned, sanitized observations |

Local data is authoritative for local history. Observed network events are distinguished from assumptions, and uncertain request outcomes are not automatically treated as successful or safe to resend.

## Documentation

| Guide | Description |
| --- | --- |
| [Development](docs/DEVELOPMENT.md) | Build, launch, diagnostics, and testing |
| [Architecture](docs/ARCHITECTURE.md) | System design and data boundaries |
| [Reliability](docs/RELIABILITY.md) | Durability and recovery principles |
| [Tool integration](docs/LOCAL_TOOL_INTEGRATION.md) | MCP and execution boundaries |
| [Product vision](docs/PRODUCT_VISION.md) | Long-term product direction |
| [Development roadmap](docs/NATIVE_CAMPAIGNS.md) | Active milestones and verification |

## Project status

Chatarium is pre-release software. The current focus is a reliable, manually controlled local workspace; automated continuation is not part of the active development scope. Protocol research and browser experiments are separate from the production client. Chatarium is an independent project, not an official OpenAI product, and does not bypass service restrictions.

## License

[MIT](LICENSE).
