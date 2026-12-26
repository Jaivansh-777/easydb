# Architecture

One program, `easydb`, contains everything. Each layer only calls the one below it.

```text
Browser ── port 8080 ──┐
                       ├── server ── engine ── data.edb + wal.log
Your app ─ port 8081 ──┘
Command line ──────────┘
```

| Part | Folder | Job |
| --- | --- | --- |
| Engine | `crates/engine` | Files, transactions, indexes, schema, queries. No network code. |
| Server | `crates/server` | HTTP API, keys and rights, rate limits, backups, hosting the dashboard |
| Command line | `crates/cli` | The `easydb` program |
| SDK | `sdk/js` | JavaScript client. `index.js` is the source; `build.mjs` writes the CommonJS copy |
| Dashboard | `dashboard` | Next.js, exported to static files that are built into the program |
| Examples | `examples` | Three small apps that use the SDK |

## Inside the engine

| File | Job |
| --- | --- |
| `pager.rs` | Pages, checksums, write-ahead log, cache, page transactions, recovery |
| `btree.rs` | B+ trees over pages |
| `encode.rs` | Records as bytes, and index keys whose byte order is value order |
| `catalog.rs` | Collections, schemas and where their trees start |
| `exec.rs` | Chooses an index, filters, sorts, and keeps indexes in step with records |
| `query/` | EasyQuery text and structured JSON, both turned into the same `Statement` |
| `check.rs` | Full integrity check |
| `db.rs` | The public API |

EasyQuery and the SDK's structured queries meet at `Statement`, so they behave the same and pass the same permission checks.

## A write, step by step

1. The server finds the key, then checks its rights against the parsed statement.
2. The engine takes the single writer lock and changes copies of pages in memory.
3. Commit appends all changed pages to the log with one checksum, then waits for the disk.
4. The new pages become visible to readers, all at once.
5. Later, a checkpoint copies logged pages into the data file and empties the log.

A failure before the end of step 3 leaves no trace.

## Two databases

API keys and the audit trail live in their own small EasyDB database in `easydb-data/system`. Restoring a backup of your data therefore never changes who has access.

## Two ports

Port 8081 accepts API keys. Port 8080 accepts only the dashboard's session cookie. Neither accepts the other's login. [docs/SECURITY.md](docs/SECURITY.md) explains why.
