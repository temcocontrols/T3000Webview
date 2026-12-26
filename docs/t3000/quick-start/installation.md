# Installation Guide

<!-- USER-GUIDE -->

Install the program on a Windows PC and open the interface in your browser. The interface belongs to the
program you already run — there is nothing else to install.

## Names in this guide

The program, its folder and its service use the program's own name. Here it is written as `<app>`. The same
table is on the [Quick Start Overview](./overview.md#names-in-this-guide).

| Written as | Means |
|---|---|
| `<app>` | your program's name — the program is `<app>.exe`, its settings file is `<app>_config.ini`, its service is `<app>` |
| `<version>` | the version you installed |
| `<install-dir>` | the folder the program is in |
| `<runtime-dir>` | the folder that holds `Database` and `ResourceFile` (usually the program folder) |
| `<download-host>` | the website or network folder you download from |

## Requirements

| | |
|---|---|
| **Windows** | 10 or 11, 64-bit |
| **Browser** | Chrome, Edge or Firefox |
| **Network** | Ethernet or Wi-Fi, to reach the controllers |
| **Ports** | 9103/TCP (interface and API), 502/TCP (Modbus TCP), 47808/UDP (BACnet/IP) |
| **Disk** | a few hundred MB for the program, plus room for the database and logs |

## 1. Get the program

Download it from `<download-host>`, or copy the folder from the network share you normally use. The
program folder looks like this — copy it whole:

```text
<install-dir>\
  <app>.exe
  <app>_config.ini
  Database\                 webview_database.db, webview_t3_device.db
  ResourceFile\webview\     the browser interface, its logs and reports
```

## 2. Run the program

1. Open `<install-dir>` and run `<app>.exe`.
2. The first time, right-click → **Run as administrator**: the firewall rule and the database files have to
   be written.
3. The program window opens. The service starts with it and listens on port **9103**.

## 3. Open the interface

There are two ways:

- **The Chrome button** at the right end of the toolbar — the program minimises and the interface opens in
  your browser, in its own browser profile so it does not mix with your normal tabs or bookmarks. Clicking
  the button again brings the same window back.
- **The address bar** — `http://localhost:9103/#/t3000/`. From another PC on the network use that PC's
  address instead of `localhost`: `http://<ip-of-that-pc>:9103/#/t3000/` (`ipconfig` shows the address, the
  port stays 9103).

The **Windows icon** in the interface header restores the program window and closes the browser window it
opened.

## 4. Check it works

1. **Inputs** lists a device with the right name and its points
2. **Dashboard** shows the device as online
3. Edit one value and commit it — on a test panel if you can
4. Close the browser and open the interface again: the same device is remembered

## Firewall

The service listens on 9103 and talks to controllers on 502 (Modbus TCP) and 47808 (BACnet/IP). If you
cannot reach the interface from another PC, or devices are not found, allow those ports:

1. **Windows Defender Firewall** → **Allow an app through firewall** → **Change settings**
2. Find **`<app>`** in the list, tick **Private** and **Public**, click **OK**
3. If it is not listed, add the ports by hand — see the Developer tab for the PowerShell version

## Updating

1. Close the browser window and the program
2. Replace the program files with the new version — keep `Database` and `<app>_config.ini` unless the release
   notes say otherwise
3. Run `<app>.exe` again; the interface comes back with your data

Your settings and data are in `<runtime-dir>` (`Database`, `ResourceFile`, `<app>_config.ini`), not in the
browser, so changing browser or clearing its cache does not lose anything.

## Troubleshooting

**The browser shows an old page** — hard-reload the page (Ctrl+F5); the browser caches the page.

**Nothing on port 9103** — the program has to be running; the service is not a Windows service unless you
installed it as one.

**Another PC cannot connect** — check the firewall above, and that you used the PC's network address, not
`localhost`.

**Devices are not found** — the scan needs UDP 47808 (BACnet) or TCP 502 (Modbus) open, and the PC on the
same network as the controllers.

**Values do not change** — check **T3000 Logs** in the interface for what the service is doing, then
**Report an Issue** if it is not obvious.

<!-- TECHNICAL -->

## What the installation contains

| Path | Content |
|---|---|
| `<install-dir>\<app>.exe` | the program; the service starts with it and listens on 9103 |
| `<install-dir>\<app>_config.ini` | program settings — the `[ServerDatabase]` section |
| `<runtime-dir>\Database\webview_database.db` | primary database |
| `<runtime-dir>\Database\webview_t3_device.db` | device data |
| `<runtime-dir>\ResourceFile\webview\` | the browser interface bundle |
| `<runtime-dir>\ResourceFile\webview\t3web\logs` | log files |
| `<runtime-dir>\ResourceFile\webview\t3web\reports` | Report an Issue bundles |
| `<runtime-dir>\ResourceFile\webview\t3web\ai-assistant` | AI assistant data |

`<runtime-dir>` is the folder the service uses as its runtime path: the executable's folder. Override it with
`T3_RUNTIME_PATH`.

## Ports and firewall

```powershell
# Interface + API
New-NetFirewallRule -DisplayName "<app> API Server" `
  -Direction Inbound -Protocol TCP -LocalPort 9103 -Action Allow

# Modbus TCP
New-NetFirewallRule -DisplayName "<app> Modbus TCP" `
  -Direction Inbound -Protocol TCP -LocalPort 502 -Action Allow

# BACnet/IP
New-NetFirewallRule -DisplayName "<app> BACnet IP" `
  -Direction Inbound -Protocol UDP -LocalPort 47808 -Action Allow
```

The API port can be changed with the `PORT` environment variable. The interface calls the API on port 9103
(`<protocol>//<hostname>:9103`), so the service has to stay on 9103 unless the interface is rebuilt.

## Verify from the command line

```powershell
# the service is up
curl.exe --noproxy "*" http://localhost:9103/api/health

# which build answered (title, exe name, version)
curl.exe --noproxy "*" http://localhost:9103/api/app-config
```

```powershell
# the ports the service holds
Get-NetTCPConnection -LocalPort 9103 -State Listen | Select-Object LocalAddress, LocalPort
```

`--noproxy "*"` matters on a PC that has a system HTTP proxy configured: without it the proxy answers the
loopback request and you see a 502 from the proxy, not from the service.

## Running without the program window

The service can be started on its own, which is what the developer setup does:

```powershell
cd api
cargo run --example run_server
```

It reads the same databases and settings as the program; start it from `<install-dir>` so it finds
`Database` and `ResourceFile`.

## Installing as a Windows service

If the PC has to serve the interface without anyone logged in:

```powershell
New-Service -Name "<app>Service" `
  -BinaryPathName "<install-dir>\<app>.exe" `
  -DisplayName "<app> Building Automation Service" `
  -StartupType Automatic

Start-Service -Name "<app>Service"
Get-Service -Name "<app>Service"
```

The service runs as LocalSystem by default, so it has to be able to read `<runtime-dir>`.

## Logs

| What | Where |
|---|---|
| service log files | `<runtime-dir>\ResourceFile\webview\t3web\logs` |
| log stream in the interface | **T3000 Logs** (WebSocket `/ws/logging_data`) |
| API debug log | `t3-webview-api-dll.log`, next to the executable |
