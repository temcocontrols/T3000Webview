# Quick Start Overview

<!-- USER-GUIDE -->

This page shows what the program is, the four steps from download to a live building, and where to read
more. The details are in the [Installation Guide](./installation.md) and the
[Configuration Guide](./configuration.md).

## Names in this guide

The program, its folder and its service use the program's own name. Here it is written as `<app>`.

| Written as | Means |
|---|---|
| `<app>` | your program's name — the program is `<app>.exe`, its settings file is `<app>_config.ini`, its service is `<app>` |
| `<version>` | the version you installed |
| `<install-dir>` | the folder the program is in |
| `<runtime-dir>` | the folder that holds `Database` and `ResourceFile` (usually the program folder) |
| `<download-host>` | the website or network folder you download from |

## What is T3000?

T3000 is a building automation program for the controllers on your site. You work with it in a browser;
the program itself talks to the controllers and serves the browser interface.

- **Monitor** — live inputs, outputs, variables and programs
- **Control** — write points, edit schedules and holidays, tune PID loops
- **Analyze** — trend logs, trend charts, fault detection (FDD)
- **Integrate** — BACnet/IP and Modbus TCP/RTU, an MCP server for AI assistants, a REST API

## The four steps

1. **Install** — install the program and run `<app>.exe` → [Installation Guide](./installation.md)
2. **Open the interface** — the Chrome button on the toolbar, or `http://localhost:9103`
3. **Add a device** — **Discover Devices** scans the network; **Buildings** groups what it found
4. **Configure** — network, database and communication settings → [Configuration Guide](./configuration.md)

## First run checklist

1. Open the interface: `http://localhost:9103/#/t3000/` on the same PC, or
   `http://<ip-of-that-pc>:9103/#/t3000/` from another PC on the network.
2. Pick a device in the list, or find one with **Discover Devices**.
3. Open **Inputs** — the points of that device should be listed with their live values.
4. Edit one value and commit it (on a test panel if you can).
5. Click the **Windows icon** in the header to go back to the program window.

## Screens

| Screen | What it is for |
|---|---|
| Home, Dashboard | the selected device at a glance |
| Inputs, Outputs, Variables, Programs | the point tables of the selected device, editable |
| Schedules, Holidays | time programs and the holiday calendar |
| PID Loops | loop parameters and tuning |
| Graphics | user graphics bound to points |
| Trend Logs, Trend Chart, Unified Trend Logging | captured history, charts and the logging policy |
| Alarms | active alarms and alarm settings |
| Haystack Tags, Auto-Tagging | tag points so they can be searched and reused |
| FDD | fault-detection rules and their findings |
| Network Points | points shared between devices |
| Array, Tables, Custom Units | reference tables |
| Buildings | sites and the devices grouped under them |
| Discover Devices | BACnet and Modbus scans |
| Tstat10 Simulator | simulate a Tstat10 controller |
| Database Configuration, Sync Configuration | local database, server database, sync |
| Design Hub, HVAC Designer, EEZ Studio | drawing and screen editors |
| Settings, Users | device settings and accounts |
| Documentation, Report an Issue, T3000 Logs | help inside the interface |

## Common tasks

**Change a setpoint** — **Inputs** or **Outputs** → pick the point → edit the value → commit.

**Find a controller** — **Discover Devices** → pick the protocol → scan → add it to a building.

**Look at history** — **Trend Logs** for what has been captured, **Trend Chart** to plot it,
**Unified Trend Logging** for what gets captured.

**Get help** — **Documentation** for the page matching the screen you are on, **T3000 Logs** for what the
service is doing, **Report an Issue** to bundle a self-check report.

<!-- TECHNICAL -->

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
