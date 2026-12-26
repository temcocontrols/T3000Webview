# Configuration Guide

<!-- USER-GUIDE -->

Where the settings are, which screen changes what, and how to keep a backup.

## Names in this guide

The program, its folder and its service use the program's own name. Here it is written as `<app>`. The same
table is on the [Quick Start Overview](./overview.md#names-in-this-guide).

| Written as | Means |
|---|---|
| `<app>` | your program's name — the program is `<app>.exe`, its settings file is `<app>_config.ini`, its service is `<app>` |
| `<install-dir>` | the folder the program is in |
| `<runtime-dir>` | the folder that holds `Database` and `ResourceFile` (usually the program folder) |
| `<backup-dir>` | the folder you keep backups in |

## Where settings live

| What | Where |
|---|---|
| the interface's own settings | `<runtime-dir>\<app>_config.ini` |
| the databases | `<runtime-dir>\Database\` |
| device settings (network, protocol, hardware, time …) | on the controller — the interface reads and writes them over the network |
| users and passwords | in the database, edited on the **Users** screen |

Settings are not stored in the browser, so changing browser or clearing its cache does not lose them.

## The Settings screen

**Settings** is for the device that is currently selected. Its tabs cover:

| Tab | What you set |
|---|---|
| Communication | who the controller talks to and how |
| Network | IP address, subnet mask, gateway, DNS |
| Protocol | BACnet / Modbus role and parameters |
| Hardware | inputs, outputs, ranges and board options |
| Time | clock, time zone, daylight saving |
| Features | optional controller features |
| DyDNS | dynamic DNS account for remote access |
| Email | SMTP server for alarm mail |
| Expansion IO | add-on IO modules |

Click **Save** to send the change to the controller. Until you do, nothing changes in the building.

## Communication settings

- **BACnet/IP** — UDP 47808. Give the controller a unique BACnet device instance and put the PC on the same
  subnet if you rely on broadcasts.
- **BACnet MSTP** — set the MAC address and baud rate; every controller on the trunk needs a unique MAC.
- **Modbus TCP** — port 502 by default. Keep the unit id consistent with the point map.
- **Modbus RTU** — set the serial port, baud rate, parity and stop bits; they must match the field devices.

The interface itself, and its API, listen on port **9103**.

## Database and sync

- **Database Configuration** — local database (SQLite) versus a shared centre database.
- **Sync Configuration** — which PC is the server and which are clients, when a shared centre database is
  used. One PC is the server (`role=server`), the rest are clients (`role=client`).
- A shared centre database can be SQL Server, PostgreSQL or MySQL; the credential is stored encrypted.

## Users

The **Users** screen manages who can sign in to the interface. Give each person their own account, and keep
one account you can still use if another is locked out.

## Backups

Your data is in `<runtime-dir>`:

1. Close the program
2. Copy `Database\` and `<app>_config.ini` to `<backup-dir>`
3. Copy `ResourceFile\webview\` as well if you want the interface and its reports

To restore, copy them back with the program closed. Do not copy the database files while the program is
running.

## Best practices

- Change one thing, check that it works, then change the next
- Keep a note of the controller serial and what you changed — **T3000 Logs** shows what the program did
- Keep the BACnet device instance and MSTP MAC addresses unique and written down
- Set the PC to a fixed IP address if other PCs or the controllers connect to it
- Keep a night-time backup of `Database\`

<!-- TECHNICAL -->

## The settings file

`<runtime-dir>\<app>_config.ini`, next to the executable. `setting.ini` is the older file name and is still
read.

```ini
[ServerDatabase]
enabled=1
role=server
```

| Key | Values |
|---|---|
| `enabled` | `1` to use a shared centre database, `0` for the local SQLite database only |
| `role` | `server` on the PC the centre database is attached to, `client` on the others |

## Database backends

| Backend | Default port | Where it is configured |
|---|---|---|
| SQLite | — | nothing to configure; the files are in `<runtime-dir>\Database` |
| SQL Server | 1433 | **Database Configuration** screen |
| PostgreSQL | 5432 | **Database Configuration** screen |
| MySQL | 3306 | **Database Configuration** screen |

Two SQLite files are in use: `webview_database.db` (primary) and `webview_t3_device.db` (device data). Both
paths can be overridden with environment variables.

## Environment variables

| Variable | Default | What it does |
|---|---|---|
| `PORT` | `9103` | port the service listens on |
| `T3_RUNTIME_PATH` | the executable's folder | overrides the runtime folder that holds `Database` and `ResourceFile` |
| `DATABASE_URL` | `sqlite://Database/webview_database.db` | primary database |
| `T3_DEVICE_DATABASE_URL` | `sqlite://Database/webview_t3_device.db` | device database |
| `SPA_DIR` | `./ResourceFile/webview/www` | folder the interface bundle is served from |
| `DOCS_DIR` | `./ResourceFile/webview/docs` | folder the documentation site (`/docs`) is served from; a dev build points it at `dist/docs` |

Additional switches exist for the developer tools (serial probe, firmware directory, documentation root,
Report-an-Issue target); search `env::var` in `api/src`.

## Configuring device settings over the API

Device settings are per serial number and are read and written through `/api/t3_device`:

| Method | Path | What it does |
|---|---|---|
| `GET` | `/api/t3_device/devices/:serial/settings/network` | read network settings |
| `PUT` | `/api/t3_device/devices/:serial/settings/network` | write network settings |
| `GET` / `PUT` | `/api/t3_device/devices/:serial/settings/communication` | communication settings |
| `GET` / `PUT` | `/api/t3_device/devices/:serial/settings/time` | clock and time zone |
| `GET` | `/api/t3_device/devices/:serial/settings/protocol` | protocol settings |
| `GET` | `/api/t3_device/devices/:serial/settings/hardware` | hardware settings |
| `GET` | `/api/t3_device/devices/:serial/settings/features` | optional features |
| `GET` | `/api/t3_device/devices/:serial/settings/dyndns` | dynamic DNS |
| `GET` | `/api/haystack/tags` | point tags |
| `GET` | `/api/fdd/rules` | fault-detection rules |

```bash
# read the network settings of device 1028
curl http://localhost:9103/api/t3_device/devices/1028/settings/network

# which build and version answered
curl http://localhost:9103/api/app-config
```

`POST /api/app-config/refresh` re-reads the build identity from the host; the interface uses it to show the
running build's own name instead of the default one.
