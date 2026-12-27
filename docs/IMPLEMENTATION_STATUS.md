# Implementation status

Version 0.1.0-rc.1. "Tested" means an automated test in this repository runs it. Run all of them with `scripts/test.sh`.

| Feature | State | Tests |
| --- | --- | --- |
| Page file, checksums, cache | Tested | `engine/tests/recovery.rs` |
| Write-ahead log and recovery | Tested: log cut at many points, torn data file, 12 kills with SIGKILL, full disk, mixed up or missing files | `recovery.rs`, `regressions.rs`, `cli/tests/cli.rs` |
| Disk errors | Tested: every write and sync of a workload fails once | `engine/tests/faults.rs` |
| Recovery after power loss | **Simulated only**, with lost and torn unsynced writes. Not tested on hardware | `faults.rs` |
| B+ trees | Tested against the standard library's map with random operations | `engine/src/btree.rs` |
| Indexes, unique fields | Tested: random queries give the same answer with and without indexes | `engine/tests/database.rs` |
| Transactions, rollback, concurrent writes, races for a unique value | Tested | `database.rs` |
| Types, required, unique, defaults, strict mode, schema changes | Tested | `database.rs` |
| EasyQuery | Tested, including random input | `engine/tests/language.rs` |
| Backup and restore | Tested, including damaged and crafted files | `database.rs`, `regressions.rs`, `server/tests/api.rs` |
| HTTP API, keys, permissions, limits, CORS | Tested over a real socket | `server/tests/api.rs` |
| Command line | Tested. The interactive prompt is only tested with piped input | `cli/tests/cli.rs` |
| JavaScript SDK, ESM, CommonJS, types | Tested against the real program | `sdk/js/test` |
| Dashboard | Tested in Chromium, light, dark and phone width | `dashboard/test` |
| Example apps | Tested, including bookings and renewals at the same moment | `examples/test.mjs` |
| CI workflow | Runs on GitHub for every push: all tests, Rust 1.89, known vulnerabilities, and an archive that is installed and tried | `.github/workflows/ci.yml` |
| Rust 1.89, the oldest version declared | Tested: all Rust tests pass | CI job `oldest-rust` |
| macOS, Windows | **Not tested** | |
| Production use | **None yet** | |
