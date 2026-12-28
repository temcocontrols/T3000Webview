# Overview

## Architecture

| Layer | What it is |
|---|---|
| Web interface | React + TypeScript single-page app (Vite), served by the local service |
| Service | Rust (axum) HTTP API, port **9103** |
| Storage | SQLite through SeaORM; optional shared centre database (SQL Server, PostgreSQL, MySQL) |
| Protocols | BACnet/IP (UDP 47808), Modbus TCP (502), Modbus RTU over serial |
| AI | MCP server (JSON-RPC over HTTP) and AI chat with SSE streaming |
| Realtime | polling over HTTP; a WebSocket only for the log stream |

## Ports

| Port | Protocol | Used by |
|---|---|---|
| 9103 | TCP/HTTP | REST API, the web interface, `/api/mcp`, `/docs` |
| 502 | TCP | Modbus TCP |
| 47808 | UDP | BACnet/IP |

## Endpoint groups

| Prefix | Content |
|---|---|
| `/api/health` | liveness probe |
| `/api/app-config` | build identity (title, exe name, version) the interface brands itself with |
| `/api/t3_device/...` | device data — inputs, outputs, variables, programs, schedules, pid-controllers, alarms, trend logs, graphics, settings |
| `/api/haystack/...` | point tags, sync, rebuild |
| `/api/fdd/...` | rules, faults, analyse |
| `/api/mcp` | MCP server — `POST` JSON-RPC, `GET` SSE stream, `DELETE` session |
| `/api/mcp/current-device` | the device the MCP tools act on |
| `/api/ai/...` | AI chat, sessions, AI-side MCP server registry |
| `/api/report/...` | Report an Issue — self-check, draft, bundle, send |
| `/api/docs/...` | documentation search and page fetch |
| `/ws/logging_data` | WebSocket log stream |
| `/docs/...` | the generated documentation site |

## Examples

```bash
# liveness
curl http://localhost:9103/api/health

# build identity the interface brands itself with
curl http://localhost:9103/api/app-config

# read input 1 of device 1028
curl http://localhost:9103/api/t3_device/inputs/1028/1

# active alarms
curl http://localhost:9103/api/t3_device/alarms/active
```

```bash
# write an input
curl -X PUT http://localhost:9103/api/t3_device/inputs/1028/1 \
  -H "Content-Type: application/json" \
  -d '{"value": 72.5}'
```

## MCP

`POST /api/mcp` speaks JSON-RPC: `initialize`, `tools/list`, `tools/call`. Every tool id is prefixed `t3_`
(`t3_ping`, `t3_describe_tool`, …); the older `t3000_` ids are still accepted as aliases. The **MCP Server**
screen shows the same configuration.

VS Code:

```json
{
  "servers": {
    "T3000": {
      "type": "http",
      "url": "http://localhost:9103/api/mcp"
    }
  }
}
```

Clients that connect through `npx mcp-remote`:

```json
{
  "mcpServers": {
    "T3000": {
      "command": "npx",
      "args": ["-y", "mcp-remote", "http://localhost:9103/api/mcp", "--allow-http"]
    }
  }
}
```

## Developing

```bash
npm install

npm run dev          # API (9103) and the Vite dev server (3003) together
npm run api          # API only  (cd api && cargo run --example run_server)
npm run client-dev   # web interface only (quasar dev)

npm run build        # production web interface bundle
npm run docs:site    # documentation site (docfx)
npm run deploy:t3000 # publish the bundle into ResourceFile/webview
```

The dev server runs on 3003 and proxies to the service on 9103, so a page opened on
`http://localhost:3003` talks to the same API as the program.

## Environment

`PORT`, `DATABASE_URL`, `T3_DEVICE_DATABASE_URL`, `T3_RUNTIME_PATH`, `DOCS_DIR` — all documented in the
[Configuration Guide](./configuration.md#environment-variables).
