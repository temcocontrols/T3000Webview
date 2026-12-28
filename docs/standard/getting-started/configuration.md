# Configuration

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
- Keep a note of the controller serial and what you changed — **`<app>` Logs** shows what the program did
- Keep the BACnet device instance and MSTP MAC addresses unique and written down
- Set the PC to a fixed IP address if other PCs or the controllers connect to it
- Keep a night-time backup of `Database\`
