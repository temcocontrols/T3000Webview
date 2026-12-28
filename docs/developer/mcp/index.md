# Haystack & Semantic Layer

## Documents

| Document | Description |
|---|---|
| [api-examples.md](./api-examples.md) | **Examples** — natural-language prompts for the MCP tools, organized by category |
| [vscode-copilot.md](./vscode-copilot.md) | **Setup** — connect VS Code Copilot to the `<app>` MCP server |
| [claude-desktop.md](./claude-desktop.md) | **Setup** — connect Claude Desktop (and Cursor, Cline, Continue.dev) to the `<app>` MCP server |

## Key Concepts

- **Haystack** — Flat tag-based semantic model for building data (`point`, `sensor`, `outside`, `air`, `temp`)
- **Brick** — Formal ontology with class hierarchy and relationships (`Outside_Air_Temperature_Sensor isPartOf AHU`)
- **Auto-Tagging** — Regex rules automatically assign tags + Brick classes to device points
- **MCP (Model Context Protocol)** — JSON-RPC protocol for exposing 74 tools to LLM agents across 18 categories: Haystack tagging, Core, Data & Metadata, Operational, Analytics, Rules Management, Alarms & Trends, Device Operations, Settings, Control Logic, Documentation

## Database Tables

| Table | Purpose |
|---|---|
| `HAYSTACK_TAGS` | Tag dictionary (synced from project-haystack.org) |
| `HAYSTACK_TAG_RELATIONS` | Tag parent-child relationships |
| `HAYSTACK_POINT_TAGS` | Point ↔ Tag assignments + Brick class |
| `AUTO_TAGGING_RULES` | Regex rules for auto-tagging (68 default rules) |

## API Routes

### MCP Server (Streamable HTTP — v4.1)

| Method | Route | Description |
|---|---|---|
| `POST` | `/api/mcp` | MCP JSON-RPC 2.0 requests (74 tools) |
| `GET` | `/api/mcp` | SSE endpoint (server → client notifications) |
| `DELETE` | `/api/mcp` | Session termination |

No bridge needed — connects directly via `"type": "http"` to `http://localhost:9103/api/mcp`.

### Haystack REST APIs
| `POST /api/haystack/auto-tagging/run` | Run auto-tagging |
| `POST /api/haystack/auto-tagging/preview` | Preview results |
| `POST /api/haystack/auto-tagging/reset` | Reset auto-tags |
| `GET/POST /api/haystack/auto-tagging/rules` | List/create rules |
| `PUT/DELETE /api/haystack/auto-tagging/rules/:id` | Update/delete rule |
| `POST /api/haystack/auto-tagging/rules/:id/toggle` | Toggle rule on/off |
| `POST /api/haystack/auto-tagging/brick-classes` | Get Brick classes |
| `GET/POST /api/haystack/tags` | List/create tags |
| `PUT/DELETE /api/haystack/tags/:name` | Update/delete tag |
| `POST /api/haystack/point-tags/read` | Read point tags |
| `POST /api/haystack/point-tags/write` | Batch write point tags |
| `POST /api/haystack/replace-tag` | Replace tag globally |
| `POST /api/haystack/rebuild` | Rebuild tags for serials |
| `POST /api/haystack/sync` | Sync from official defs.json |

See **Protocol** on this page for the MCP
transport and method schemas, and **Tool Manifest** for the tool list.

## Frontend Pages

| URL | Component | Description |
|---|---|---|
| `/t3000/haystack-tags` | `HaystackTagsPage` | Standard tag browser + sync |
| `/t3000/custom-tags` | `CustomTagsPage` | User-defined tag management |
| `/t3000/auto-tagging-mcp` | `AutoTaggingMcpPage` | Auto-tagging rules + MCP server (PLANNED) |

## Rust Modules

```
api/src/haystack/          ← Haystack v2 + Auto-Tagging + MCP
api/migration/src/         ← Database migrations
```
