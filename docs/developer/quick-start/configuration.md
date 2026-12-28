# Configuration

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
