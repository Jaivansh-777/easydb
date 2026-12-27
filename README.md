# EasyDB

[![CI](https://github.com/Jaivansh-777/easydb/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Jaivansh-777/easydb/actions/workflows/ci.yml)

A small database server with its own storage engine, written in Rust. It stores JSON-like records, answers queries written in plain English words or as structured JSON, and comes as one program with an HTTP API, a dashboard and a command line.

```text
add customer with name "Rahul" and city "Sirsa"
show customers where city is "Sirsa" sorted by name
```

> **Status: 0.1.0-rc.1, a pre-release.** The features below work and are tested, including recovery after a killed process. EasyDB has not run in production anywhere, has had no outside review, and its behaviour in a real power cut is untested. Read the [limitations](#limitations) before you store anything that matters.

**Contents:** [Overview](#overview) · [Capabilities](#capabilities) · [Install](#install) · [Quick start](#quick-start) · [Queries](#queries) · [JavaScript SDK](#javascript-sdk) · [Transactions](#transactions-and-consistency) · [Storage](#storage-engine) · [Recovery](#write-ahead-log-and-recovery) · [Execution](#indexes-and-query-execution) · [API and dashboard](#api-and-dashboard) · [Backup](#backup-and-restore) · [Configuration](#configuration) · [Command line](#command-line) · [Benchmarks](#benchmarks) · [Limitations](#limitations) · [Testing](#testing) · [Roadmap](#roadmap)

## Overview

EasyDB is meant for the data behind small websites and internal tools: contact forms, bookings, members, products. It tries to solve three problems at that size:

- **Setup.** One command creates a database, starts it and opens an editor for the data. No separate server, cloud account or schema is needed.
- **Access.** People who do not write SQL can read and change data with sentences or in a table.
- **Safe defaults.** It listens only on the local machine, each app gets a key with only the rights it needs, and every change is synced to disk before it is confirmed.

The design follows a few rules:

- **Simple mechanisms that can be tested thoroughly.** One writer, whole pages in the log, no background threads that change data.
- **Refuse instead of guessing.** A sentence has one meaning or is an error. Damaged or mixed up files are reported, not opened.
- **No hidden dependencies.** The engine does not use another database, and queries do not use AI. The language is a [fixed grammar](docs/QUERY_LANGUAGE.md).
- **Claims need evidence.** The documents say which test shows a property and which properties are not shown.

If you need several servers, joins, analytics or a long record of reliability, use an established database.

![EasyDB in one process: clients, two HTTP ports, access control, the engine and its files](docs/architecture/diagrams/system.svg)

## Capabilities

| Area | Included |
| --- | --- |
| Storage | 8 KB pages with checksums, write-ahead log, crash recovery, B+ trees |
| Transactions | One request or a batch of up to 1,000 changes, all or nothing, serializable |
| Queries | Plain words or structured JSON, filters, sorting, paging, nested fields, parameters |
| Schema | Optional: types, required, unique, defaults, indexes, strict mode |
| Access | Hashed API keys, rights per collection and action, rate limits, browser origin rules, audit trail |
| Tools | Command line, dashboard, JavaScript SDK with types, backup, restore, integrity check |

[Implementation status](docs/IMPLEMENTATION_STATUS.md) lists the test for each part.

![The table editor in the dashboard](docs/images/table.png)

## Install

### From a release archive

For 64 bit Linux on Intel or AMD. The archive holds the program with its dashboard, the documentation, the SDK and the examples. Download it with its `.sha256` file from the [releases](https://github.com/Jaivansh-777/easydb/releases), then:

```sh
sha256sum -c easydb-*.tar.gz.sha256
tar xzf easydb-*.tar.gz
mkdir -p ~/.local/bin && cp easydb-*/easydb ~/.local/bin/
easydb version
```

If `easydb` is an unknown command, [add its folder to your PATH](docs/INSTALLATION.md).

### From source

You need [Rust](https://rustup.rs) 1.89 or newer and [Node](https://nodejs.org) 22 or newer. Node builds the dashboard, which is compiled into the program.

```sh
git clone https://github.com/Jaivansh-777/easydb.git && cd easydb
npm --prefix dashboard ci && npm --prefix dashboard run build
cargo install --locked --path crates/cli
```

EasyDB is not on crates.io. The crate and the npm package named `easydb` are unrelated projects.

## Quick start

```sh
easydb open shop
```

This creates a database in the folder `shop`, starts it in the background and opens the dashboard, already signed in. The same command opens it again later. On a machine without a browser, add `--no-browser` to get a link.

```sh
cd shop
easydb query 'add customer with name "Rahul" and city "Sirsa"'
easydb query 'show all customers'
easydb status
easydb stop
```

[Getting started](docs/GETTING_STARTED.md) continues from here.

## Queries

```text
show the first 10 orders
find customers where age is greater than 18 and city is not "Hisar"
show name and city from customers sorted by name limit 20
count orders where paid is true
update customer where name is "Rahul" set city to "Rohtak"
delete customer where name is "Rahul"
```

Changing or deleting everything needs the word `all`. A mistake returns the position and a hint. [The whole language](docs/QUERY_LANGUAGE.md), with its grammar.

Never paste input into a query. Send it as a parameter:

```sh
curl http://127.0.0.1:8081/v1/query \
  -H "Authorization: Bearer $EASYDB_API_KEY" -H "Content-Type: application/json" \
  -d '{"query": "show customers where city is :city", "params": {"city": "Sirsa"}}'
```

## JavaScript SDK

For Node 18 or newer. It is not on npm yet, so install it from the archive or the source folder:

```sh
npm install ./path/to/easydb/sdk/js
```

```js
import { EasyDB } from "@easydb/client";

const db = new EasyDB({ url: "http://127.0.0.1:8081", apiKey: process.env.EASYDB_API_KEY });
const customers = db.collection("customers");

const rahul = await customers.add({ name: "Rahul", city: "Sirsa" });
await customers.where("city", "is", "Sirsa").sort("name").get();
await customers.find(rahul.id).update({ city: "Hisar" });
await customers.find(rahul.id).delete();
```

`easydb keys create website --allow customers:create,read,update,delete` makes a key for it. `easydb status` shows the address as **API**.

Use the SDK on your server, never inside a web page, where every visitor can read the key. [SDK guide](docs/JAVASCRIPT_SDK.md)

## Transactions and consistency

A request is a transaction. Several changes can share one:

```js
await db.batch((b) => {
  b.collection("customers").add({ name: "Asha", city: "Hisar" });
  b.collection("customers").add({ name: "Vikram", city: "Rohtak" });
});
```

- **Atomic:** all changes are kept or none.
- **Serializable:** one write transaction runs at a time, and each read sees one committed state. This holds within one request, not over several.
- **Durable, if the disk is honest:** a change is confirmed after `fdatasync`. A disk that confirms too early can lose it.

Readers do not wait for a writer that is working. A commit waits for reads that already run, and new reads wait behind it. [Details and evidence](docs/architecture/TRANSACTIONS_AND_RECOVERY.md)

## Storage engine

Data lives in `data.edb`, a file of 8 KB pages, each with a CRC-32 checksum. Every collection is a B+ tree from id to record, and every index is another tree. Large values continue on overflow pages. A page is verified when it is read from disk. [File formats, trees and invariants](docs/architecture/STORAGE_ENGINE.md)

## Write-ahead log and recovery

A commit appends all changed pages to `wal.log` as one batch with a checksum. Later a checkpoint copies them into `data.edb`. When EasyDB opens, it applies complete batches and drops an incomplete last one, which was never confirmed. If confirmed data was damaged, it refuses to open.

| Situation | Evidence |
| --- | --- |
| Process killed | Tested with a real process and SIGKILL |
| Disk error or full disk | Tested by making each write and sync fail |
| Power loss | **Simulated only**, with lost and torn unsynced writes. Not tested on hardware |

[Every step, with its reasons to refuse](docs/architecture/TRANSACTIONS_AND_RECOVERY.md#crash-recovery)

## Indexes and query execution

EasyDB takes the first rule that applies: exact id, equality on a unique field, equality on an indexed field, a range on an indexed field, and otherwise it reads the whole collection. There are no statistics and no cost estimates. Only conditions joined with `and` at the top level can use an index. The full filter is checked on every record afterwards, so an index changes the speed, not the answer.

`easydb query --json` shows the choice as `plan` and the number of records read as `scanned`. [Query execution](docs/architecture/QUERY_EXECUTION.md)

## API and dashboard

One process listens on two ports, both on 127.0.0.1 by default:

| Port | For | Login |
| --- | --- | --- |
| 8081 | HTTP API, used by the SDK and the command line | `Authorization: Bearer <key>` |
| 8080 | Dashboard | Session cookie |

If these are taken when `easydb open` creates a database, it picks two free ones. The dashboard is a static site inside the program and uses the same API handlers.

| Route | Purpose |
| --- | --- |
| `GET /health` | Answers without a key |
| `GET /v1/status` | Version, sizes, counters |
| `POST /v1/query` | EasyQuery text with parameters |
| `POST /v1/batch` | Several changes in one transaction |
| `/v1/collections`, `/v1/collections/{name}` | List, create, change, drop |
| `/v1/collections/{name}/fields/{field}` | Set or remove a field |
| `/v1/collections/{name}/records`, `.../records/{id}` | Add, read, change, delete |
| `POST /v1/collections/{name}/query`, `count`, `update`, `delete` | Structured filters |
| `/v1/keys`, `/v1/settings`, `/v1/backups`, `/v1/activity`, `/v1/check` | Administration |

[Security guide](docs/SECURITY.md) · [Security model](docs/architecture/SECURITY_MODEL.md) · [Self-hosting](docs/SELF_HOSTING.md)

## Backup and restore

```sh
easydb backup shop.easydb
easydb restore shop.easydb
```

Both work while EasyDB runs. A backup is one consistent file and contains no API keys. Commits wait while it is written, reads continue. A restore checks the whole file before it changes anything, and keeps the current data as another backup. Schedule backups yourself, for example with cron.

## Configuration

`easydb.json` is read at start. `dataDir` is relative to it.

| Setting | Default | Allowed | Meaning |
| --- | --- | --- | --- |
| `dataDir` | `easydb-data` | | Where data lives |
| `host` | `127.0.0.1` | | Address to listen on |
| `apiPort`, `dashboardPort` | 8081, 8080 | | |
| `cacheMb` | 64 | 1 to 65536 | Memory for recently used pages |
| `maxBodyMb` | 5 | 1 to 64 | Largest request |
| `maxRows` | 1000 | 1 to 100000 | Most records in one answer |
| `queryTimeoutMs` | 10000 | 10 to 600000 | When slow reads are stopped |
| `rateLimitPerMinute` | 6000 | 1 to 10000000 | Requests per key |
| `allowedOrigins` | none | | Websites whose pages may call the API |

## Command line

| Command | What it does |
| --- | --- |
| `easydb open [folder] [--no-browser]` | Create if needed, start, and open the dashboard |
| `easydb init` | Create a database in this folder and print an admin key |
| `easydb start [--background] [--host <address>]` | Start the server |
| `easydb stop`, `easydb status` | Stop it, or show its state |
| `easydb collections` | List collections |
| `easydb query '<text>' [--json]` | Run one query |
| `easydb shell` | Type queries one after another |
| `easydb backup [file]`, `easydb restore <file> [--yes]` | Save or replace all data |
| `easydb check` | Verify every page, record and index |
| `easydb keys list`, `create`, `revoke` | Manage API keys |
| `easydb version` | Show the version |

`--config <file>` chooses another database than the one in the current folder. Commands that work with data also run while the server is stopped.

## Benchmarks

Median time of one operation, measured in the engine **without HTTP**. Both of two runs are shown.

| Operation | 1,000 records | 100,000 | 1,000,000 |
| --- | ---: | ---: | ---: |
| Read by id, warm | 0.002 / 0.002 ms | 0.002 / 0.004 ms | 0.004 / 0.009 ms |
| Find by a unique field, warm | 0.004 / 0.005 ms | 0.005 / 0.009 ms | 0.011 / 0.018 ms |
| Find without an index | 1.0 / 0.931 ms | 55.6 / 68.7 ms | 704 / 1002 ms |
| Add one record and sync | 0.905 / 1.0 ms | 0.718 / 2.2 ms | 2.0 / 2.6 ms |
| Add 1,000 records in one commit | 26.9 / 27.3 ms | 28.7 / 44.5 ms | 32.3 / 36.0 ms |

- **Machine:** Intel Core i5-11320H with 4 cores, 15 GiB of memory, Solidigm NVMe disk, btrfs with compression, Linux 7.3.5, rustc 1.99.0.
- **Data:** records with 7 fields, one unique and one other index. A million records take 310 MB.
- **Limits of these numbers:** the laptop was busy with other programs, and the runs differ by more than ten times in places. Read them as an order of magnitude. There is no comparison with other databases, because none was measured under the same conditions.

[Method, percentiles, concurrency, cold reads and recovery times](docs/BENCHMARKS.md)

## Limitations

**Not supported:** replication and failover, joins, sums and grouping, full-text ranking, transactions over several requests, encryption on disk, built-in HTTPS, separate dashboard users.

**By design or not solved yet:**

- One writer at a time. A slow read can delay a commit and the reads behind it.
- Changes have no time limit. Adding an index to a million records took 16 to 34 seconds in our tests, and other writes waited.
- Sorts without a suitable index, and updates or deletes by filter, load all matches into memory. A restore loads the whole file.
- One record is at most 4 MB. The data file does not shrink.
- The file format and the API may change before 1.0.

**Not tested:** power loss on real hardware, macOS, Windows, network file systems, databases over about 310 MB, and production use.

**Do not use it** for data that has no other copy, for several servers that share one data folder, or open to the internet without a proxy that adds HTTPS and connection limits.

## Testing

```sh
scripts/test.sh
```

This builds everything and runs the checks that CI runs: formatting, lints, the Rust tests, the SDK and the examples against a real server, and the dashboard in Chromium. The dashboard tests need a browser once: `cd dashboard && npx playwright-core install chromium`.

`cargo test` runs only the Rust tests, after the dashboard was built once. They include random operations compared with a simple model, simulated power cuts and disk errors, and a check that every query in these documents is valid. The SDK tests run every JavaScript example.

## Roadmap

None of this exists yet, and the order may change.

1. **Before anyone relies on it:** power-loss tests on hardware, macOS and Windows, a time limit for changes, connection limits, an npm release under a final name, an outside security review, a stable file format.
2. **Next:** scheduled backups, indexes over several and nested fields, sums and grouping, sorting and restoring without loading everything into memory.
3. **Later:** snapshot reads, group commit, encryption, read replicas.

[Full roadmap](docs/ROADMAP.md)

## Documentation

- **Use it:** [Getting started](docs/GETTING_STARTED.md) · [Installation](docs/INSTALLATION.md) · [Query language](docs/QUERY_LANGUAGE.md) · [JavaScript SDK](docs/JAVASCRIPT_SDK.md) · [Self-hosting](docs/SELF_HOSTING.md) · [Security](docs/SECURITY.md) · [Questions](docs/FAQ.md) · [Examples](examples/README.md)
- **Understand it:** [Overview](docs/architecture/OVERVIEW.md) · [Storage engine](docs/architecture/STORAGE_ENGINE.md) · [Transactions and recovery](docs/architecture/TRANSACTIONS_AND_RECOVERY.md) · [Query execution](docs/architecture/QUERY_EXECUTION.md) · [Security model](docs/architecture/SECURITY_MODEL.md) · [Trade-offs](docs/architecture/TRADEOFFS.md)

## Contributing and license

Bug reports and changes are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) has the setup and the rules, and [SECURITY.md](SECURITY.md) says how to report a vulnerability privately.

[MIT license](LICENSE)
