# Installation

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
| log stream in the interface | **`<app>` Logs** (WebSocket `/ws/logging_data`) |
| API debug log | `t3-webview-api-dll.log`, next to the executable |
