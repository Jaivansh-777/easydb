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

`data.edb` and `wal.log` belong together and carry the same id. Never copy or delete only one: EasyDB refuses to open a pair that does not match, or a data file whose log is missing. Use `easydb backup`, which is safe while EasyDB runs. A backup is one complete file and needs no log.

## Pages

`data.edb` is a row of 8 KB pages. Each starts with a CRC-32 checksum. When a page is read from disk, EasyDB verifies it and checks that everything on the page stays inside it. Page 0 is the header. Page 1 starts the catalog, the tree that lists collections.

| Page type | Content |
| --- | --- |
| Leaf | Keys with their values |
| Internal | Keys that lead to child pages |
| Overflow | Part of a value larger than 1800 bytes |
| Free | Ready for reuse |

Freed pages are reused. The file does not shrink by itself.

## Trees

Each collection is a B+ tree from id to record. Each index is another tree whose key is the field's value followed by the record's id. Values are encoded so that comparing bytes gives the same order as comparing values: empty, false, true, numbers, dates, text.

Generated ids start with the time in milliseconds, so new records go to the end of the tree and come out in the order they were added. If the computer's clock is set back and EasyDB is restarted, records added after that sort before the newest old ones until the clock has caught up.

## Commits and recovery

A commit writes all changed pages to `wal.log` as one batch with a checksum, then calls `fsync`. Only after that is the change visible or confirmed to you.

When EasyDB opens, it reads the log from the start:

- Complete batches are applied.
- An incomplete batch at the end was never confirmed. It is dropped.
- A damaged batch followed by a good one means confirmed data was harmed. EasyDB refuses to open and says so, instead of hiding the loss.
- Damage to the very last batch cannot be told apart from an interrupted write, so that one commit is dropped.

About every 1000 changed pages, a checkpoint copies the log into `data.edb`, syncs it and empties the log. A crash in the middle is harmless, because the log still has every page.

If the disk is full or reports an error during a write, EasyDB stops all writes until it is restarted. Reads continue. The commit that failed was not confirmed, but it may have reached the disk. After the restart it is there completely or not at all, so check before you repeat it.

## What the evidence is

| Situation | How it was tested | What that shows |
| --- | --- | --- |
| The process is killed | A real process, stopped with SIGKILL 12 times while it writes | No confirmed commit is lost. The operating system survives, so this says nothing about the disk |
| Power is lost | **Simulated.** A test records every write and sync, then builds about 1800 disk images in which unsynced 512-byte sectors are lost at random, and opens each one. Half of them lose power again during recovery | The order of writes and syncs is right, if the disk keeps what it confirmed |
| Power is lost on real hardware | **Not tested** | |
| The disk returns an error | Every write, length change and sync in a workload fails once | Writes stop, reads stay correct, and no confirmed commit is lost |
| The disk is full | A real process with a file size limit | The same |
| Files are cut, changed or mixed up | Files edited by tests | EasyDB reports it instead of returning wrong data |

The simulation does not cover the file system's own metadata, such as the creation of the files.

## Transactions

| Promise | How |
| --- | --- |
| All or nothing | Changes stay in memory until the commit |
| Isolation: **serializable** | One write transaction at a time, and each read sees one committed state |
| Durable | A confirmed change has been synced to disk |

Reads run at the same time as a writer. A commit waits for running reads to finish, and new reads wait for that commit, so one slow read can briefly hold up everyone. Reads are stopped after 10 seconds by default. Backups and full checks delay commits until they are done, but not other reads.

This holds for one request. Data your app read earlier may have changed by the time it writes.

Durability depends on the disk honouring `fsync`. Some cheap drives and virtual machines do not.

## Checking

`easydb check` verifies the checksum of every page it reads from disk, the order of every tree, that each page is used exactly once, that every index agrees with its records, that unique values are unique, and that every record fits its schema. A restore runs the same check on the backup before it changes anything.

## Limits

| | |
| --- | --- |
| Record | 4 MB |
| Id | 200 bytes |
| Indexed text | 766 bytes or less, depending on content |
| Fields in a schema or record | 200 |
| Nesting | 32 levels |
| File size | 32 TB in theory. The largest tested is about 310 MB, with a million records |
