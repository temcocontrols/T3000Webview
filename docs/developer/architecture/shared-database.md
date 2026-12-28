# Shared Database

By default every PC keeps its data in local SQLite files. A **shared centre database** lets several PCs
write device data and trend logs into one database (SQL Server, PostgreSQL or MySQL) on one of them.

The setup steps are on the Standard Guide: [Shared database overview](../../standard/shared-database/overview.md),
[SQL Server setup](../../standard/shared-database/sql-server-setup.md),
[centre DB configuration](../../standard/shared-database/center-db-configuration.md).

## Where the mode is set

`<runtime-dir>\<app>_config.ini`, next to the executable:

```ini
[ServerDatabase]
enabled=1
role=server
```

| Key | Values | Meaning |
|---|---|---|
| `enabled` | `1` / `0` | `1` turns the shared centre database on |
| `role` | `server` / `client` | `server` on the PC the centre database is attached to, `client` on the others |

The same values are shown by `GET /api/database/server/status`.

## Roles

| Role | What the PC does |
|---|---|
| `server` | owns the connection to the centre database. Writes go to the centre database **and** are replicated to its local SQLite files (dual write). |
| `client` | registers with the server, polls it for the device list and trend data, and does not write to the centre database itself. |
| off (`enabled=0`) | local SQLite only, exactly as a stand-alone PC. |

Registration is by heartbeat: a client announces itself and the server keeps the list of the PCs that are
currently online.

## Backends

| Backend | Value | Default port |
|---|---|---|
| SQLite | `sqlite` | — (local files, no server) |
| SQL Server | `mssql` | 1433 |
| PostgreSQL | `postgres` | 5432 |
| MySQL | `mysql` | 3306 |

The backend and its connection settings are stored in the local SQLite configuration table; the password is
stored encrypted, not in clear text.

## Local databases

| File | Content |
|---|---|
| `<runtime-dir>\Database\webview_database.db` | primary local database (configuration, backend settings, credentials) |
| `<runtime-dir>\Database\webview_t3_device.db` | local device data |

Paths can be overridden with `DATABASE_URL` and `T3_DEVICE_DATABASE_URL`.

## Endpoints

Database and backend configuration — `/api/database/...`:

| Method | Path | Purpose |
|---|---|---|
| `GET` | `/api/database/config` | current database configuration |
| `GET` | `/api/database/stats` | database size and table statistics |
| `POST` | `/api/database/initialize` | create the schema |
| `POST` | `/api/database/optimize` | run maintenance |
| `POST` | `/api/database/partition/ensure` | create/maintain the trend log partitions |
| `POST` | `/api/database/partition/check` | verify the partitions |
| `POST` | `/api/database/cleanup/old` | delete old records |
| `GET` | `/api/database/files` | files tracked in the database |
| `GET` | `/api/database/trendlog/query` | query trend log rows |

Backend configuration — `/api/database/backend/...`:

| Method | Path | Purpose |
|---|---|---|
| `GET` / `POST` | `/api/database/backend/config` | read / write the backend and connection settings |
| `GET` | `/api/database/backend/status` | backend status |
| `POST` | `/api/database/backend/test` | test the connection |
| `POST` | `/api/database/backend/init-schema` | create the schema on the backend |
| `POST` | `/api/database/backend/scan` | look for an existing centre database |
| `GET` | `/api/database/backend/ini` | what the settings file says |

Server and registry — `/api/database/server/...`:

| Method | Path | Purpose |
|---|---|---|
| `GET` | `/api/database/server/status` | this PC's role and whether the centre database is reachable |
| `POST` | `/api/database/server/heartbeat` | client heartbeat |
| `GET` | `/api/database/server/registry` | the list of known PCs |
| `POST` | `/api/database/server/ping-client` | check that a client answers |

Sync status — `/sync-status` (no `/api` prefix):

| Method | Path | Purpose |
|---|---|---|
| `POST` | `/sync-status` | record a sync step |
| `GET` | `/sync-status/:serialNumber` | all sync status rows of a device |
| `GET` | `/sync-status/:serialNumber/:dataType` | the latest row for one data type |

## Example

```bash
# is this PC a server or a client, and is the centre database reachable?
curl http://localhost:9103/api/database/server/status

# which PCs are registered with this server?
curl http://localhost:9103/api/database/server/registry

# backend settings and connection state
curl http://localhost:9103/api/database/backend/config
curl http://localhost:9103/api/database/backend/status
```
