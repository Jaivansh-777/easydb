# Roadmap

Nothing here exists yet. The order is a proposal.

## Before anyone relies on it

- Power-loss testing with a device that drops unsynced writes
- Tests on macOS and Windows
- A time limit for changes, not only for reads
- Limits on open connections and slow clients
- Ready-made downloads and an npm release under a final name
- An outside security review
- A stable file format with an upgrade path

## Next

- Scheduled backups
- Indexes over several fields and nested fields
- Sums, averages and grouping
- Sorting large results without loading them all into memory
- Restoring large backups without loading them into memory

## Later

- Snapshot reads, so long reads never delay commits
- Group commit, for more small writes per second
- Encryption of the data file
- Read replicas
- SDKs for other languages
