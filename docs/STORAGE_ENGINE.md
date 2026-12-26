# Storage engine

For people who want to know what happens to their data on disk.

## Files

| File in `easydb-data` | Content |
| --- | --- |
| `data.edb` | All records, indexes and schemas |
| `wal.log` | The newest commits, not yet copied into `data.edb` |
| `lock` | Prevents two programs from opening the same data |
| `system/` | API keys and the audit trail, in the same format |
| `backups/` | Backups made in the dashboard |
| `server.json` | How the command line reaches the running server |

`data.edb` and `wal.log` belong together. Never copy or delete only one. Use `easydb backup`, which is safe while EasyDB runs.

## Pages

`data.edb` is a row of 8 KB pages. Each starts with a CRC-32 checksum that is verified when the page is read from disk. Page 0 is the header. Page 1 starts the catalog, the tree that lists collections.

| Page type | Content |
| --- | --- |
| Leaf | Keys with their values |
| Internal | Keys that lead to child pages |
| Overflow | Part of a value larger than 1800 bytes |
| Free | Ready for reuse |

Freed pages are reused. The file does not shrink by itself.

## Trees

Each collection is a B+ tree from id to record. Each index is another tree whose key is the field's value followed by the record's id. Values are encoded so that comparing bytes gives the same order as comparing values: empty, false, true, numbers, dates, text.

Generated ids start with the time, so new records go to the end of the tree and come out in the order they were added.

## Commits and recovery

A commit writes all changed pages to `wal.log` as one batch with a checksum, then calls `fsync`. Only after that is the change visible or confirmed to you.

When EasyDB opens, it reads the log from the start:

- Complete batches are applied.
- An incomplete batch at the end was never confirmed. It is dropped.
- A damaged batch followed by a good one means confirmed data was harmed. EasyDB refuses to open and says so, instead of hiding the loss.

About every 1000 changed pages, a checkpoint copies the log into `data.edb`, syncs it and empties the log. A crash in the middle is harmless, because the log still has every page.

If the disk reports an error during a write, EasyDB stops all writes until it is restarted. Reads continue.

## Transactions

| Promise | How |
| --- | --- |
| All or nothing | Changes stay in memory until the commit |
| Isolation: **serializable** | One write transaction at a time, and each read sees one committed state |
| Durable | A confirmed change has been synced to disk |

Reads run at the same time as a writer. A commit waits for running reads to finish, and new reads wait for that commit. Reads are stopped after 10 seconds by default. Making a backup delays commits until the copy is done.

This holds for one request. Data your app read earlier may have changed by the time it writes.

Durability depends on the disk honouring `fsync`. Some cheap drives and virtual machines do not.

## Checking

`easydb check` verifies every checksum, the order of every tree, that each page is used exactly once, and that every index agrees with its records.

## Limits

| | |
| --- | --- |
| Record | 4 MB |
| Id | 200 bytes |
| Indexed text | 766 bytes or less, depending on content |
| Fields in a schema or record | 200 |
| Nesting | 32 levels |
| File size | 32 TB in theory. The largest tested is about 30 MB |
