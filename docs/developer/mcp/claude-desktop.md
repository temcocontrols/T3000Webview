# Claude Desktop MCP Setup

> [Back to MCP Server tab](/#/t3000/ai-assistant/mcp)

Connect Claude Desktop to the `<app>` MCP server to let Claude query devices, read/write points, manage Haystack tags, and run analytics.

Covers: **Claude Desktop**, **Cursor**, **Cline**, **Continue.dev** — all use the same `mcp-remote` approach.

---

## Prerequisites

- `<app>` API running on port `9103`
- <a href="https://nodejs.org/" target="_blank">Node.js</a> installed (provides `npx`)
- Claude Desktop installed

---

## Step 1: Open Claude Settings

Open Claude Desktop → **Settings** → **Developer** → **Edit Config**

| | |
|---|---|
| ![Settings](images/claude1.png) | ![Config](images/claude2.png) |

---

## Step 2: Paste the Config

Replace `<host>` with `localhost` (local) or the machine's LAN IP (remote):

```json
{
  "mcpServers": {
    "T3000": {
      "command": "npx",
      "args": [
        "-y",
        "mcp-remote",
        "http://<host>:9103/api/mcp",
        "--allow-http"
      ]
    }
  }
}
```

Example for local:
```json
{
  "mcpServers": {
    "T3000": {
      "command": "npx",
      "args": [
        "-y",
        "mcp-remote",
        "http://localhost:9103/api/mcp",
        "--allow-http"
      ]
    }
  }
}
```

| | |
|---|---|
| ![Settings](images/claude3.png) | ![Config](images/claude4.png) |

---

## Step 3: Restart Claude Desktop

Close and reopen Claude Desktop. On first run, `npx` will automatically download `mcp-remote`.

---

## Step 4: Verify Connection

Look for the **plug icon** in Claude's interface — it confirms the MCP server is connected.

---

## Step 5: Try a Query

Ask Claude any of these:

| Query | Expected Tool |
|---|---|
| *List the Haystack auto-tagging rules* | `t3_haystack_list_rules` |
| *Show me the input points for device T3-NB-ESP* | `t3_device_get_points` |

See the full [MCP API examples](/#/t3000/documentation/developer/mcp/api-examples) for prompt examples across the tool categories.

---

## Other Clients

| Client | Config Location | Config Format |
|---|---|---|
| **Cursor** | `.cursor/mcp.json` | Same as Claude Desktop |
| **Cline** | MCP Servers view in VS Code | Same as Claude Desktop |
| **Continue.dev** | `config.json` | Same as Claude Desktop |

---

## Troubleshooting

| Issue | Fix |
|---|---|
| `npx` not found | Install Node.js from <a href="https://nodejs.org/" target="_blank">nodejs.org</a> |
| Connection refused | Ensure `<app>` API is running on port 9103 |
| Tools not appearing | Check Claude logs: `Help` → `View Logs` |
| 74 tools expected | Verify you see the categories: Haystack, Core, Data, Operational, Analytics, Tasks, Memory, Navigation, Rules, Alarms, Device Ops, Settings, Control Logic, Documentation, Reports |

---

## Available Tools (74)

`tools/list` returns all 74 tools. The groups below cover the most-used ones.

| Category | Tools |
|---|---|
| **Haystack** | `t3_haystack_list_tags`, `t3_haystack_get_point_tags`, `t3_haystack_search_points`, `t3_haystack_auto_tag`, `t3_haystack_preview_tags`, `t3_haystack_list_rules`, `t3_haystack_get_brick_class` |
| **Core** | `t3_ping`, `t3_get_version`, `t3_describe_tool` |
| **Data & Metadata** | `t3_device_list`, `t3_device_get_points`, `t3_point_get_metadata`, `t3_metadata_search`, `t3_point_search` |
| **Operational** | `t3_point_read`, `t3_point_write`, `t3_point_read_batch`, `t3_point_write_batch`, `t3_point_batch_metadata` |
| **Analytics** | `t3_haystack_validate`, `t3_haystack_export` |
| **Rules** | `t3_rule_toggle`, `t3_rule_create` |
| **Alarms & Trends** | `t3_alarm_list`, `t3_alarm_acknowledge`, `t3_trendlog_query` |
| **Device Operations** | `t3_trendlog_list`, `t3_trendlog_export`, `t3_device_refresh`, `t3_schedule_list` |
| **Settings** | `t3_settings_read`, `t3_settings_write`, `t3_device_control` |
| **Control Logic** | `t3_program_list`, `t3_program_read`, `t3_alarm_settings_read`, `t3_users_list`, `t3_graphics_list` |
| **Documentation** | `t3_doc_list`, `t3_doc_read`, `t3_pid_list`, `t3_holiday_list`, `t3_building_summary` |

| | |
|---|---|
| ![Settings](images/claude5.png) | ![Config](images/claude6.png) |
