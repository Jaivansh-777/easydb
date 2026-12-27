# Release readiness

Review of EasyDB 0.1.0-rc.1 on 2026-12-27, on one Linux machine. Nothing has been published, pushed or deployed.

**Verdict: ready for a public 0.1.0 marked as a pre-release, once the blockers below are cleared. Not ready for data that has no other copy.** There has been no production use, no outside review and no power-loss test on real hardware.

## Blockers

1. **CI has never run.** `.github/workflows/ci.yml` is written and every script it calls passes here, but GitHub has not executed it.
2. **Private vulnerability reports must be switched on** in the repository settings before the repository becomes public. `SECURITY.md` sends people there.
3. **The SDK cannot be published under its present name.** On npm the package `easydb` and the scope `@easydb` belong to someone else. Until it is renamed it is installed from the archive or the source, which works. Recommended: a scope that matches the owner's account, such as `@jaivansh-777/easydb`. That scope did not exist on 2026-12-27, but only registering it proves that it is free.

Cleared since the first review: the Rust tests pass on 1.89, the oldest declared version, and no dependency has a known vulnerability.

## Recommended version

`0.1.0-rc.1` now, then `0.1.0` marked as a pre-release. The file format and the API can still change before 1.0.

License: MIT, already in place. All 109 parts in the release archive carry their own license text, and the ones found are permissive. This is not legal advice.

## Verified capabilities

| Area | Evidence |
| --- | --- |
| Records, schema, indexes, unique fields, transactions, plain-word queries | Engine tests, including random operations compared with a simple model |
| Commits survive a killed process | A real process stopped with SIGKILL 12 times while writing |
| Recovery from lost and torn writes | **Simulated** power cuts: 1,778 disk images from 126 disk operations, some cut again during recovery |
| Disk errors and a full disk | Each write and sync fails once; a real process with a file size limit |
| Damaged, mixed up or crafted files are refused | `regressions.rs`, `recovery.rs` |
| Keys, permissions, sessions, rate limits, origins | Server tests over real HTTP |
| Dashboard | 12 tests in a real browser, also with the browser slowed down 12 times |
| SDK, and every JavaScript example in the guides | Run against the real program |
| Three example apps | Automated tests, and started by hand from a clean install |

Process kill and power loss are different claims. The first was tested for real. The second was only simulated: it shows that EasyDB orders its writes and syncs correctly if the disk keeps what it confirmed. [Details](architecture/TRANSACTIONS_AND_RECOVERY.md#what-the-evidence-is).

## Bugs found and fixed

Every fix in the first two groups has a regression test, except where noted. The tests written for the first review pass were run against the old code and failed there.

**Could lose, hide or damage data**

- An update or default value could nest so deep that the record, or the whole list of collections, became unreadable.
- `data.edb` and `wal.log` from different copies were combined silently. A missing log or shortened data file was not noticed at once.
- A crafted backup with valid checksums could crash the restore.
- `unique` was not enforced for fields defined from Rust without `indexed`.
- Updates could create nested field names that adding a record refuses.
- New records could sort before older ones after a fast import and a restart.
- A new database folder was not synced to its parent folder (no direct test).

**Access and availability**

- Changing a setting in the dashboard permanently saved a temporary `--host`, which could leave the database open to the network.
- Keys without `read` could see record counts.
- An impossible collection name crashed the request that creates a key.
- Reads waited for a whole backup or check if a commit arrived meanwhile.
- Uploaded backups had open file permissions, and a failed backup left half a file behind (the second part has no test).
- The example apps listened on every network interface (checked by hand).
- Printed addresses used `localhost`, which another local program could answer.

**Dashboard, guides and packaging**

- The table jumped back to page one if you paged within a quarter of a second after opening it, and could go past the last page.
- One SDK example in the guide could not run. All of them are now tested.
- The release program contained the builder's home folder path 218 times. The release script removes it and refuses an archive that has it.

## Test results

Run with rustc 1.99.0 and Node 24.22.2. No test is disabled or skipped.

| Command | Result |
| --- | --- |
| `scripts/test.sh` | Passed in 72 seconds. It runs all lines below |
| `scripts/check-files.sh` | No database files, secrets or private paths |
| `npm --prefix dashboard run build`, `run typecheck` | Passed |
| `cargo fmt --all --check` | Passed |
| `cargo clippy --locked --workspace --all-targets -- -D warnings` | Passed |
| `cargo test --locked --workspace` | 67 passed, 0 failed |
| `npm --prefix sdk/js test` | 9 passed, 0 failed |
| `npm --prefix examples test` | 3 passed, 0 failed |
| `npm --prefix dashboard test` | 12 passed, 0 failed |
| `SLOWDOWN=12 npm --prefix dashboard test` | 12 passed, 0 failed (separate run) |
| `scripts/release.sh` in a fresh clone | Passed. Archive of 2.7 MB; checksum and first run verified |
| `scripts/try-release.sh dist/easydb-*.tar.gz` | Passed. Installs the archive in an empty home folder and follows the README, including its JavaScript example and the three apps |
| `rustup run 1.89 cargo test --locked --workspace` | 67 passed, 0 failed |
| `scripts/audit.sh` | Passed |
| `cargo install` and [Getting started](GETTING_STARTED.md) with an empty home folder | Passed. Crates came from the local download cache |

During the review the dashboard tests failed several times on a busy machine. The causes were a waiting limit of 5 seconds, one test that did not wait for the table, and the paging bug above. All three are fixed. With 24 busy processes on 8 threads the old tests did not finish at all, and that extreme was not repeated.

`scripts/audit.sh` found no known vulnerability on 2026-12-27: `cargo audit` 0.23.0 over 167 Rust packages, and `npm audit` over the dashboard, the SDK and the examples, development packages included.

## Benchmark results

Engine only, without HTTP, on a busy laptop with NVMe and btrfs. First run / second run:

| p50 | 1,000 records | 100,000 | 1,000,000 |
| --- | ---: | ---: | ---: |
| Read by id, warm | 0.002 / 0.002 ms | 0.002 / 0.004 ms | 0.004 / 0.009 ms |
| Find by a unique field, warm | 0.004 / 0.005 ms | 0.005 / 0.009 ms | 0.011 / 0.018 ms |
| Find without an index | 1.0 / 0.931 ms | 55.6 / 68.7 ms | 704 / 1002 ms |
| Add one record and sync | 0.905 / 1.0 ms | 0.718 / 2.2 ms | 2.0 / 2.6 ms |
| Add 1,000 records in one commit | 26.9 / 27.3 ms | 28.7 / 44.5 ms | 32.3 / 36.0 ms |
| Recovery after a kill (one measurement) | 57.5 / 82.5 ms | 108.4 / 131.7 ms | 828.5 / 73.4 ms |

The runs differ by more than ten times in places, so read these as an order of magnitude. [Method, percentiles, concurrency, cold reads, index cost and recovery](BENCHMARKS.md).

## Remaining limitations

- One writer at a time. A slow read can hold up a commit, and that commit holds up new reads.
- Changes have no time limit and keep all matches in memory. Indexing a million records took 16 to 34 seconds.
- A restore needs several times the size of the backup in memory.
- No joins, sums, replication, encryption on disk or HTTPS of its own.
- Tested on Linux only. The program needs glibc 2.39 or newer when built on this machine; CI builds on an older system.

## Known risks

- After a disk error, the commit that failed may still be there after a restart. It is complete or absent, never half.
- Damage to the very last log entry looks like an interrupted write, so that commit is dropped.
- Durability relies on the disk keeping what it confirms.
- Other web servers on the same host name receive the dashboard's cookie from the browser.
- Untrusted clients can hold connections open. Put a proxy in front.

The [security model](architecture/SECURITY_MODEL.md) has the complete list.

## Installation

From a release archive, copy the program `easydb` to `~/.local/bin`. [Details](INSTALLATION.md). From source, with Rust 1.89 and Node 22 or newer:

```sh
npm --prefix dashboard ci && npm --prefix dashboard run build
cargo install --locked --path crates/cli
easydb open shop
```

To make an archive for others, follow [Making a release](RELEASING.md).
