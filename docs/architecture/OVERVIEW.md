# Architecture overview

EasyDB is one program. It holds a storage engine, an HTTP server, a dashboard and a command line. This page shows the parts and how they talk. The other pages go into detail:

| Document | Question it answers |
| --- | --- |
| [Storage engine](STORAGE_ENGINE.md) | What is on disk, and why does it look like that? |
| [Transactions and recovery](TRANSACTIONS_AND_RECOVERY.md) | What is guaranteed, and what happens after a crash? |
| [Query execution](QUERY_EXECUTION.md) | How does a query find its records? |
| [Security model](SECURITY_MODEL.md) | Who is trusted, and what stops the others? |
| [Trade-offs](TRADEOFFS.md) | Which choices were made, and what do they cost? |

These pages describe version 0.1.0-rc.1 and were written from its source. Where something is assumed and not tested, they say so.

## System architecture

![Clients call two HTTP routers in one process. Both use the same handlers and two engine instances, each with its own files](diagrams/system.svg)

- **Two ports, one set of handlers.** The API port accepts keys, the dashboard port accepts only its session cookie. After that both run the same code, so the dashboard can do nothing that the API cannot. The dashboard has no private way into the data.
- **Rights are checked on the parsed statement.** EasyQuery text and the SDK's structured queries become the same `Statement` before anyone asks whether the key may run it. No string is inspected to guess what a query does.
- **Database work leaves the network threads.** Handlers run it with `tokio::task::spawn_blocking`, because it waits for locks and disks.
- **Keys live in a second database.** `easydb-data/system` is an ordinary EasyDB database with the collections `keys` and `events`. A restored backup therefore never changes who has access.

## Components and dependencies

![Crates and engine modules with arrows from the user of an interface to its provider](diagrams/components.svg)

| Part | Folder | Job |
| --- | --- | --- |
| Engine | `crates/engine` | Files, transactions, indexes, schema, queries |
| Server | `crates/server` | HTTP, keys and rights, limits, backups, serving the dashboard |
| Command line | `crates/cli` | The `easydb` program |
| SDK | `sdk/js` | JavaScript client without dependencies |
| Dashboard | `dashboard` | Next.js, exported to static files that are compiled into the program |
| Examples | `examples` | Three small apps that use the SDK |

The engine is a library without network code. It can be used from Rust without the server, and most of its tests do that.

| Engine module | Job | Interface it offers |
| --- | --- | --- |
| `pager.rs` | Pages, checksums, log, cache, recovery | `Pages` to read, `PagesMut` to change |
| `btree.rs` | B+ trees over pages | `get`, `put`, `remove`, `scan` |
| `encode.rs` | Records as bytes, index keys that sort as bytes | Functions |
| `catalog.rs` | Collections, schemas, where their trees start | `Collection` |
| `exec.rs` | Access paths, filters, sorting, keeping indexes in step | `get`, `count`, `write`, `set_field` |
| `query/` | EasyQuery text and structured JSON | `Statement` |
| `check.rs` | Full integrity check | `run` |
| `db.rs` | The public API | `Database`, `Transaction` |

Trees and queries work on the traits `Pages` and `PagesMut`, not on files. That is why the same code runs in a read, in an unfinished write transaction and on a backup that is being checked.

Not everything fits a strict order, and the drawing leaves some arrows out:

- `pager` calls `btree::validate` to check a page that was just read, so the two depend on each other.
- `api` and `auth` also depend on each other: `auth` returns the error type of `api`.
- `exec` and `catalog` name the page traits of `pager`. `catalog` and `check` also use `value` and `encode`.
- The command line uses a few engine items directly, such as the parser.

## Runtime and deployment

![All programs on one machine, with the server listening on two loopback ports. A reverse proxy is needed for other machines](diagrams/runtime.svg)

- **One process owns the files.** It holds an operating system lock on `lock`, and a second process is refused. There is no shared access and no replication.
- **The command line has two ways in.** It reads the server's address and a random token from `server.json`, which only the owner of the files can read, then uses HTTP. If no server runs, it takes the lock, opens the files and calls the same API code inside its own process. Commands therefore behave the same either way.
- **The token changes at every start** and is not stored in the database.
- **Both ports listen on 127.0.0.1** unless you change it. EasyDB speaks plain HTTP. For other machines, put a proxy with HTTPS in front of the API port and leave the dashboard port private. [Self-hosting](../SELF_HOSTING.md) has the steps.
- **Stopping** with `easydb stop` or Ctrl+C gives running requests up to five seconds to finish, then empties the log. Stopping any other way is safe too, but the next start has to recover.

## How the drawings are made

`node scripts/diagrams.mjs` writes the SVG files in `diagrams/`. Edit that script, not the files. CI fails if they do not match.
