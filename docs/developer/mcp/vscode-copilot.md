# VS Code Copilot MCP Setup

> [Back to MCP Server tab](/#/t3000/ai-assistant/mcp)

Connect VS Code Copilot to the `<app>` MCP server to let Copilot query devices, read/write points, and manage Haystack tags.

---

## Prerequisites

- `<app>` API running on port `9103`
- <a href="https://marketplace.visualstudio.com/items?itemName=GitHub.copilot" target="_blank">GitHub Copilot extension</a> installed in VS Code (includes built-in MCP support)

---

## Step 1: Create MCP Config

In your project root, create `.vscode/mcp.json`. For global access across all projects, place it at `C:\Users\<username>\AppData\Roaming\Code\User\mcp.json` (Windows) or `~/.config/Code/User/mcp.json` (macOS/Linux).

```json
{
  "servers": {
    "T3000": {
      "type": "http",
      "url": "http://<host>:9103/api/mcp"
    }
  }
}
```

Replace `<host>` with `localhost` (local) or the machine's LAN IP (remote).

> **Note:** VS Code uses `"servers"` (not `"mcpServers"` like Claude Desktop).

| | |
|---|---|
| ![Settings](images/vscode1.png) | ![Config](images/vscode2.png) |

---

## Step 2: Reload VS Code

Press `Ctrl+Shift+P` → type **Reload Window** → press Enter.

---

## Step 3: Verify Connection

Press `Ctrl+Shift+P` → type **MCP: List Servers** → press Enter.

Confirm the `T3000` server shows as **connected**. If it shows an error or "disconnected", check that:
- The `<app>` API is running on port 9103
- The URL in `mcp.json` is reachable (ping the host)

| | |
|---|---|
| ![Settings](images/vscode3.png) | ![Config](images/vscode4.png) |

---

## Step 4: Try a Query

Open Copilot Chat and test any tool:

| Ask Copilot | Expected Tool |
|---|---|
| *List the Haystack auto-tagging rules* | `t3_haystack_list_rules` |
| *Show me the input points for device T3-NB-ESP* | `t3_device_get_points` |

See the full [MCP API examples](/#/t3000/documentation/developer/mcp/api-examples) for prompt examples across the tool categories.

---

## Troubleshooting

| Issue | Fix |
|---|---|
| Tools not appearing | Reload VS Code window (`Ctrl+Shift+P` → Reload Window) |
| Connection refused | Ensure `<app>` API is running on port 9103 |
| Config not picked up | Verify file is at `.vscode/mcp.json` (not `mcpServers`) |
| Tools list but calls fail | Check `<app>` API logs for errors |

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
