# Changelog

## 0.1.0-rc.1, release candidate

First version: storage engine, EasyQuery, HTTP API, command line, JavaScript SDK, dashboard and three examples.

### Fixed during the release review

Storage:

- An update or a default value could nest data so deep that the record, or the whole list of collections, could not be read again.
- `data.edb` and `wal.log` from different copies were combined without a warning, and a missing log or a data file that was cut short was not noticed at once.
- A crafted backup with correct checksums could crash the restore. Now every page and record is checked first.
- Reads waited for a whole backup or integrity check if a commit arrived meanwhile.
- After a fast import and a restart, new records could sort before older ones.
- Updates could create nested field names that adding a record refuses.
- A new database folder was not synced to its parent folder.
- `unique` was not enforced for fields defined from Rust code without `indexed`.

Access and settings:

- Changing a setting in the dashboard also saved a temporary `--host` and a resolved `dataDir`, after which the database could be open to the network or not be found.
- Collection names that cannot exist crashed the request that created a key.
- Keys without `read` could see how many records a collection has.
- Printed addresses use 127.0.0.1 instead of `localhost`, which another local program could answer.
- Uploaded backups were readable by other users if copied out of the data folder. A backup that could not be written completely was left behind.
- The example apps listened on every network interface.

Added: simulated power cuts and disk errors in the tests, benchmarks from 1,000 to 1,000,000 records, a security model, CI and a release script. The architecture is described in `docs/architecture`, with diagrams.

The file format gained an id that links the log to the data file. Databases from earlier builds open as before.

### First features

`easydb open` creates, starts and opens a database in one step. In the dashboard, tables can start from ready-made columns, and rows are typed straight into the table.
