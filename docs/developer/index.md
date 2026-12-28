# Developer Guide

Reference for everyone who integrates with the program: the REST API, the WebSocket log stream, the
control messages between the interface and the controller host, the Design Studio API, the MCP server and
the shape of the data on disk.

Everything in this guide is public. How-to instructions for end users are in the **Standard Guide** — switch
to it in the documentation panel.

## Start here

1. [Quick start](./quick-start/overview.md) — architecture, ports, endpoint groups, examples
2. [Installation](./quick-start/installation.md) — what the installation holds, firewall, service, logs
3. [Configuration](./quick-start/configuration.md) — settings file, environment variables, device settings over the API

## Sections

| Section | What it covers |
|---|---|
| **Quick start** | architecture, ports, endpoint groups, examples, build and run commands |
| **API reference** | REST API, WebSocket API, per-area endpoint reference |
| **Building platform** | overview, BACnet commands and protocol, data structures, device settings |
| **Control messages** | the message index and one page per message |
| **Actions** | action 3, 16 and 17 and the point update APIs |
| **Design Studio API** | screen JSON format and its endpoints |
| **MCP** | Model Context Protocol server: Claude Desktop, VS Code Copilot, API examples |
| **Devices** | LAN scanner, FFI device tree |
| **Architecture** | system overview, device loading, shared database, status bar |
| **Design hub** | the HVAC designer |
| **Guides** | best practices, performance tuning, FAQ, troubleshooting |
| **Archive** | earlier development notes, kept for reference |

## Conventions

| Written as | Means |
|---|---|
| `<app>` | the program's own name — `<app>.exe`, `<app>_config.ini`, service `<app>` |
| `<install-dir>` | the folder the program is in |
| `<runtime-dir>` | the folder holding `Database` and `ResourceFile` (usually `<install-dir>`) |
| `<repo>` | your checkout of this repository (the webview and these docs) |
| `<host-repo>` | your checkout of the desktop host application's source — `<host-repo>/T3000/...` are its C++ sources |

The API is served on port **9103**: `http://localhost:9103/api/...`. Every MCP tool id is prefixed `t3_`;
the older `t3000_` ids are still accepted as aliases.
