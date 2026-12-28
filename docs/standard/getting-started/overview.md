# Overview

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

## What is `<app>`?

`<app>` is a building automation program for the controllers on your site. You work with it in a browser;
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
| Documentation, Report an Issue, `<app>` Logs | help inside the interface |

## Common tasks

**Change a setpoint** — **Inputs** or **Outputs** → pick the point → edit the value → commit.

**Find a controller** — **Discover Devices** → pick the protocol → scan → add it to a building.

**Look at history** — **Trend Logs** for what has been captured, **Trend Chart** to plot it,
**Unified Trend Logging** for what gets captured.

**Get help** — **Documentation** for the page matching the screen you are on, **`<app>` Logs** for what the
service is doing, **Report an Issue** to bundle a self-check report.
