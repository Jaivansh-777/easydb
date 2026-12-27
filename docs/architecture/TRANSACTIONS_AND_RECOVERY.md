# Transactions and recovery

What a confirmed change means, what other requests can see, and what happens after a crash. The code is in `pager.rs` and `db.rs`.

## What is supported

| Property | State | Because |
| --- | --- | --- |
| Atomic | Yes | Changes stay in memory until one log batch with one checksum holds all of them |
| Consistent with the schema | Yes, for types, required and unique fields | Checked inside the transaction. There are no foreign keys or custom rules |
| Isolated: **serializable** | Yes, for one request | One write transaction at a time. Each read sees one committed state |
| Durable | **Only if the disk keeps what it confirms** | The reply is sent after `fdatasync`. Tested by killing the process and by simulation, not by cutting real power |

A transaction is one request: a statement, or a batch of up to 1,000 operations. HTTP and the SDK have no transaction that stays open over several requests. Data your app read earlier may have changed by the time it writes. A unique field, or an update with a filter on the old value, protects against that. From Rust, `Database::transaction` can read and write in one transaction.

## Write path

![Nine steps from the request to the reply. The change is durable after the log is synced in step six](diagrams/write-path.svg)

1. Steps 1 and 2 happen before any lock, so a bad request costs others nothing.
2. The writer lock is held from step 3 to step 8. Other writers wait, readers do not.
3. A write works on private copies of pages. Rolling back means dropping them, and there is no undo log.
4. The batch goes to the log in one write, followed by one `fdatasync`. This wait is most of the time of a small change.
5. Publishing swaps the new pages in under a lock that waits for reads already running. New reads wait behind it. So a slow read together with a commit can briefly hold up everyone, which is why reads have a time limit.
6. A checkpoint follows if the log holds 1,000 pages or 32 MB. If it fails, the commit is still valid and is confirmed, but later writes are refused.

Changes have no time limit. Backups and full checks take the writer lock, so commits wait for them. Reads do not.

## Crash recovery

![Steps when a database is opened, with the reasons to refuse on the right, then the checkpoint](diagrams/recovery.svg)

**Startup.** Opening always runs these steps, and there is no separate repair mode. After a normal stop the log is empty and steps 4 and 5 find nothing.

**Replay.** Recovery is redo only. A log batch holds whole pages, so applying it twice gives the same result, and a page torn by an interrupted checkpoint is simply overwritten. Uncommitted changes never reach either file.

**Torn or damaged?** An incomplete batch at the end was never confirmed, so it is dropped. If a good batch follows a bad one, confirmed data was harmed, and EasyDB refuses to open instead of hiding the loss. One case cannot be told apart: damage to the very last batch looks like an interrupted write, so that one commit is dropped.

**Checkpoint.** The data file is synced before the log is emptied. At every moment, at least one of the two files has a complete copy of each committed page.

**Mixed files.** The log carries the id of its data file, and transaction numbers must follow each other. A log from another database or another moment is refused.

## Disk errors

After a failed write or sync, nobody knows what the disk holds. EasyDB then stops all writes with `WRITES_STOPPED` until it is restarted. Reads continue from the last published state.

The commit that failed was not confirmed, but it may have reached the disk. After the restart it is there completely or not at all. Check before you repeat it. An app that chooses its own record ids can repeat an add safely, because a second one is refused.

## What the evidence is

| Situation | How it was tested | What that shows |
| --- | --- | --- |
| The process is killed | A real process, stopped with SIGKILL 12 times while it writes | No confirmed commit is lost. The operating system survives, so this says nothing about the disk |
| Power is lost | **Simulated.** A test records every write and sync, then builds about 1,800 disk images in which unsynced 512-byte sectors are lost at random, and opens each one. Half of them lose power again during recovery | The order of writes and syncs is right, if the disk keeps what it confirmed |
| Power is lost on real hardware | **Not tested** | |
| The disk returns an error | Every write, length change and sync in a workload fails once | Writes stop, reads stay correct, and no confirmed commit is lost |
| The disk is full | A real process with a file size limit | The same |
| Files are cut, changed or mixed up | Files edited by tests | EasyDB reports it instead of returning wrong data |

The tests are `faults.rs`, `recovery.rs` and `regressions.rs` in `crates/engine/tests`, and `crates/cli/tests/cli.rs`.

## Assumptions

These are not verified by EasyDB or its tests:

- The disk keeps data after it confirms `fdatasync`. Some cheap drives and virtual machines do not.
- The file system keeps a new file after the file and its folder were synced. The simulation covers file contents, not the file system's own metadata.
- A sector that was not being written does not change. If it does, the checksum finds it, but only a backup brings it back.
- Memory is correct. A bit that flips before the checksum is computed is stored as if it were right.

## Limitations

- Write speed does not grow with more threads, and commits are not grouped.
- The whole log is read into memory at start. It is about 32 MB at most, unless a single transaction was larger.
- A restore loads the whole backup into memory and commits it as one transaction.
- There is no recovery to a point in time. A restore brings back the moment of the backup.
