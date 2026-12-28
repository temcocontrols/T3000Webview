# What's New (Beta)

The program now has a browser interface. It is the same program — same toolbar, same devices, same data — so
everything you already work with is there: Inputs, Outputs, Variables and Trend Logs.

New with it:

- **Haystack tags** — tag devices and points, and let auto-tagging suggest the rest
- **MCP tools and the AI Assistant** — ask questions about your system in plain language
- **The Designer** — HVAC schematics and LVGL / EEZ Studio screens, drawn in the browser, deployed to the device
- **Shared centre database** — trend logs and device data in one central database shared by several PCs

## At a glance

| | |
|---|---|
| **Open it** | the **Chrome button** at the right end of the toolbar |
| **Go back** | the **Windows icon** in the interface header |
| **Nothing else to install** | the interface is served by the program on port 9103 |
| **Your data stays where it is** | same database, same devices, same names |

![the Chrome button in the toolbar](images/01-t3000-toolbar-chrome-button.png)

![the interface open in the browser](images/02-new-interface-in-browser.png)

## Your first five minutes

1. Start the program and click the **Chrome button** in the toolbar.
2. Check that **Inputs** lists one of your devices with the right name and points.
3. Edit one value and commit it — on a test panel if you can.
4. Click the **Windows icon** to go back to the program window.

## 1. Opening the interface

Two ways:

1. **From the toolbar** — click the **Chrome button** at the right end of the toolbar. The program minimises
   and the interface opens in your browser (Chrome, Edge or Firefox). The browser opens on a profile that
   belongs to the program, so it does not mix with your normal tabs or bookmarks. Clicking the button again
   brings the same window back.
2. **From the address bar** — `http://localhost:9103/#/t3000/` while the program is running. From another PC
   on the network use that PC's address instead of `localhost`, for example
   `http://192.168.1.50:9103/#/t3000/` (`ipconfig` shows the address; the port stays 9103).

**To go back**, click the **Windows icon** in the interface header. It restores the program window and closes
the browser window the program opened.

**What you need**

- Windows 10 or 11, and Chrome, Edge or Firefox
- Nothing from the internet: the program serves everything from your own PC on port 9103

![the web address in the browser's address bar](images/03-address-bar-url.png)

## 2. What to look at

| Area | Where in the interface | Document |
|---|---|---|
| Inputs, Outputs, Variables | **Inputs**, **Outputs**, **Variables** | [Inputs](../data-points/inputs.md), [Outputs](../data-points/outputs.md), [Variables](../data-points/variables.md) |
| Trend logs | **Trend Logs**, **Trend Policy**, **Trend Chart** | [Trend Logs](../screens/trendlogs.md) |
| Haystack tags | **Haystack Tags**, **Auto-Tagging** | — |
| MCP tools and AI Assistant | **AI Assistant**, **MCP Server** | [MCP setup](../../developer/mcp/index.md) |
| Designer — HVAC | **Design Hub** → HVAC | — |
| Designer — LVGL / EEZ Studio | **Design Hub** → LVGL | [Design Studio manual](../displays/eez-studio/01-overview.md) |
| Shared centre database | **Database Configuration** | [Shared database](../shared-database/overview.md) |

### Inputs, Outputs, Variables

The everyday point lists as sortable, searchable tables. Sort by a column, search for a point, edit a value
and commit it — the same works for outputs and variables.

![Inputs page](images/05-inputs-page.png)
![Outputs page](images/051-outputs-page.png)
![Variables page](images/052-variables-page.png)
![one point being edited and committed](images/06-edit-and-commit-point.png)

### Trend logs

A trend centre, trend policies (what gets logged and how often) and the chart. Start a trend on an input, set
the interval and the number of samples, watch it collect, then open it in the chart and change the range.

![Trend Logs list](images/07-trend-logs-list.png)
![trend chart](images/08-trend-chart.png)

### Haystack tags

Tagging for devices and points, plus auto-tagging that proposes the tags for you. Tag a device, review the
suggestions, then search or filter by tag.

![Haystack Tags](images/09-haystack-tags.png)
![Auto-Tagging suggestions](images/10-auto-tagging.png)

### MCP tools and the AI Assistant

The MCP (Model Context Protocol) tools expose your system to an AI assistant, which can answer questions about
points, trends and devices and help you configure them. The **MCP Server** screen lists the tools and shows
the settings an AI client needs.

![AI Assistant answering a question](images/11-ai-assistant-0.png)
![AI Assistant answering a question](images/11-ai-assistant-1.png)
![MCP tools page](images/12-mcp-tools.png)

### The Designer — HVAC and LVGL / EEZ Studio

Your graphics and embedded screen projects, made in the browser and deployed to the device. The **Design Hub**
is the starting point: create a drawing by type, pick the device, then edit and deploy. HVAC drawings are
schematics for one graphic slot of a device; LVGL 9.5 projects open in the EEZ Studio editor.

A drawing belongs to **one device and one graphic slot** — the hub tells you when a slot is already taken, so
you can open the existing drawing instead of overwriting it.

![Design Hub dashboard](images/13-design-hub-dashboard.png)
![HVAC schematic being edited](images/14-hvac-schematic.png)
![LVGL / EEZ Studio editor](images/15-lvgl-eez-studio.png)

### Shared centre database

The trend logs and device data of several PCs kept in **one central database** (Microsoft SQL Server,
PostgreSQL or MySQL) instead of every PC keeping its own copy — the reason a trend started on one PC can be
read from another. Install SQL Server Express, enable TCP/IP, then point the program at that server in
**Database Configuration** and start a trend. Open the same trend from a second PC to confirm both write into
the central database.

**Note:** SQL Server Express allows up to 10 GB per database — plan for SQL Server Standard or higher if you
expect more.

![Database Configuration with the central server filled in](images/16-center-db-configuration-0.png)
![the same trend read from a second PC](images/16-center-db-configuration-1.png)

## 3. Where the documents are

They are built into the program: open **Documentation** in the interface (or the help menu). The **Standard
Guide** tab holds the user chapters, the **Developer Guide** tab the API, the control messages and the MCP
setup.

![the documentation page inside the interface](images/17-documentation-page.png)

## 4. Notes

- Some screens are still being completed; the program window stays the reference for anything critical.
- The interface uses a browser profile of its own, so sign-ins, extensions and bookmarks from your normal
  profile do not apply.
- Nothing is removed by using the interface: your program, its settings and its database stay as they are.

## 5. Feedback

Tell us what you notice — a wrong value, a slow page, a missing screen. A screenshot and the version number
shown in the top bar make a report easier to reproduce; **Report an Issue** in the interface bundles both for
you.
