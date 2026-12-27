# EasyDB

**A database anyone can understand.**

EasyDB stores the data behind small websites and apps: contact forms, bookings, members, products. You can ask it questions in plain words, use it from JavaScript, or open its dashboard and edit records like a table.

```text
add customer with name "Rahul" and city "Sirsa"
show customers where city is "Sirsa" sorted by name
```

It is one program with its own storage engine, written in Rust. It does not run on top of another database, and it needs no cloud account and no AI service. The plain-word queries follow a [fixed grammar](docs/QUERY_LANGUAGE.md), so the same sentence always means the same thing.

> **Status: 0.1, early.** The features listed below work and are tested, including recovery after a killed process. EasyDB has not yet run in production anywhere. Keep backups, and read the [limits](#limits) first.

![The table editor](docs/images/table.png)

## Quick start

**With a release archive** (64 bit Linux on Intel or AMD), nothing else is needed. In the unpacked folder:

```sh
mkdir -p ~/.local/bin && cp easydb ~/.local/bin/
easydb open shop
```

**From the source code** you need [Rust](https://rustup.rs) 1.89 or newer and [Node](https://nodejs.org) 22 or newer:

```sh
npm --prefix dashboard ci && npm --prefix dashboard run build
cargo install --locked --path crates/cli
easydb open shop
```

That is all. It creates a database in the folder `shop`, starts it and opens the dashboard, already signed in. Choose **New table**, pick a ready-made one or your own columns, then type rows straight into the table.

![Making a table from a ready-made one](docs/images/new-table.png)

If `easydb` is an unknown command, [add its folder to your PATH](docs/INSTALLATION.md).

You can do the same with sentences:

```sh
cd shop
easydb query 'add customer with name "Rahul" and city "Sirsa"'
easydb query 'show all customers'
```

## From JavaScript

The SDK is not on npm. **The npm package called `easydb` is a different project.** Install ours from this folder:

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

The address is the one that `easydb status` shows as **API**. It is port 8081 unless that was taken when the database was created.

Use the SDK on your server, never inside a web page. [How to keep keys safe](docs/SECURITY.md).

## What works today

| Area | Included |
| --- | --- |
| Storage | Pages with checksums, write-ahead log, crash recovery, B+ tree indexes, unique fields |
| Transactions | Several changes together or not at all, serializable |
| Queries | Plain words or structured, filters, sorting, paging, nested fields, parameters |
| Schema | Optional: types, required, unique, defaults, strict mode |
| Access | Hashed API keys, rights per collection, rate limits, browser origin rules |
| Tools | Command line, dashboard, JavaScript SDK with types, backup and restore |

[IMPLEMENTATION_STATUS.md](IMPLEMENTATION_STATUS.md) says how each part is tested.

## Limits

- One server, one process. No replication and no automatic failover.
- One write transaction at a time. Reads run together with a writer, but a long read delays the moment a commit finishes.
- A query that sorts without an index, and an update or delete by filter, load all matches into memory. Restoring a backup loads the whole file into memory.
- Changes have no time limit. Only reads do. Adding or changing a field of a large collection loads it into memory and holds up other writes: 16 to 34 seconds for a million records in our tests.
- Recovery after power loss is tested by [simulation](docs/STORAGE_ENGINE.md#what-the-evidence-is), not on real hardware.
- One record can be 4 MB at most. Store files somewhere else.
- No joins, sums or full-text ranking.
- No built-in HTTPS or encryption of the data file. See [self-hosting](docs/SELF_HOSTING.md).
- Developed and tested on Linux only. macOS and Windows are untested.
- The file format may change before 1.0.

## Speed

On a busy laptop with an SSD and 100,000 records, half of all reads by id took 0.004 ms or less inside the engine, a search without an index about 60 ms, and saving one record usually 1 to 2 ms because it waits for the disk. HTTP adds to that and was not measured. [Method and all results, up to a million records](docs/BENCHMARKS.md).

## Learn more

- [Getting started](docs/GETTING_STARTED.md)
- [Installation](docs/INSTALLATION.md)
- [Query language](docs/QUERY_LANGUAGE.md)
- [JavaScript SDK](docs/JAVASCRIPT_SDK.md)
- [Self-hosting](docs/SELF_HOSTING.md)
- [Security guide](docs/SECURITY.md) and [threat model](docs/THREAT_MODEL.md)
- [Storage engine](docs/STORAGE_ENGINE.md)
- [Questions](docs/FAQ.md)
- [Three example apps](examples/README.md)
- [Architecture](ARCHITECTURE.md), [decisions](DECISIONS.md) and [roadmap](ROADMAP.md)

[Contributions](CONTRIBUTING.md) are welcome. [RELEASE-READINESS.md](RELEASE-READINESS.md) has the state of the latest review. [MIT license](LICENSE).
