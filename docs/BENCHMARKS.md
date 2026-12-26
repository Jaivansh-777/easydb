# Benchmarks

Measured on 27 December 2026 with `cargo bench -p easydb-engine --bench engine`.

- **Machine:** laptop, Intel Core i5-11320H (4 cores, 8 threads), 16 GB RAM, Solidigm 512 GB NVMe SSD, btrfs, Linux 7.3
- **Data:** 100,000 customer records with 7 fields, a unique index and a number index. 30 MB on disk
- **Method:** calls the engine directly, without HTTP. Every commit waits for `fsync`. The data fits in the 64 MB cache, so reads do not touch the disk. One run, with other programs open

| Operation | Operations | Per second | p50 ms | p99 ms |
| --- | ---: | ---: | ---: | ---: |
| Insert, 1000 records per commit | 100000 | 37710 | 25.755 | 54.786 |
| Insert, 1 record per commit | 1000 | 1367 | 0.660 | 1.325 |
| Insert, 1 record per commit, 8 threads | 1000 | 1261 | 5.877 | 20.893 |
| Read by id | 50000 | 483532 | 0.002 | 0.003 |
| Read by id, 8 threads | 200000 | 1316695 | 0.004 | 0.010 |
| Unique index lookup through EasyQuery | 20000 | 210202 | 0.004 | 0.009 |
| Same lookup without an index (full scan) | 10 | 32 | 31.398 | 32.218 |
| First 20 by indexed field | 5000 | 48483 | 0.019 | 0.036 |
| Update by id, 1 per commit | 1000 | 1382 | 0.657 | 1.373 |
| Delete by id, 1 per commit | 1000 | 1250 | 0.672 | 1.352 |
| Full integrity check | 1 | 9 | 114.391 | 114.391 |

Records: 101000. Data file: 30.1 MB. Reopen: 20.1 ms.

The two millisecond columns are per call, so the first row shows the time for 1000 records.

What to take from this:

- Adding records in groups is far faster than one by one, because each commit waits for the disk once.
- More threads do not make small writes faster. There is one writer.
- An index matters: the same lookup was thousands of times slower without one.
- Data larger than the cache will read more slowly. That case has not been measured, and neither has the HTTP API.

No comparison with other databases was made. Run it on your own machine before deciding: `EASYDB_BENCH_DIR` chooses the disk.
