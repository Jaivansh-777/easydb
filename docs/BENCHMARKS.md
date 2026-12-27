# Benchmarks

How fast the storage and query engine is on one laptop, and how to measure it on yours.

```sh
cargo bench -p easydb-engine --bench engine                                           # up to 100,000 records
EASYDB_BENCH_SIZES=1000,10000,100000,1000000 cargo bench -p easydb-engine --bench engine   # 4 minutes, about 1.5 GB of disk
```

`EASYDB_BENCH_DIR` chooses another folder, for example on another disk. Temporary files are deleted at the end.

## Read this first

- **These numbers are for the engine called directly from Rust.** Requests over HTTP, the SDK and the dashboard add time that was not measured.
- **The machine was not idle.** A browser, a development server and other programs ran at the same time, with a load average between 6 and 20 on 8 threads. The two runs differ by more than ten times in places. Every cell shows both: first run / second run. Treat them as an order of magnitude.
- There is no comparison with other databases, because none was measured under the same conditions.

## Machine

| | |
| --- | --- |
| Processor | Intel Core i5-11320H, 4 cores, 8 threads, on mains power, `powersave` governor |
| Memory | 15 GiB, about half in use |
| Disk | Solidigm SSDPFINW512GZL, 512 GB NVMe |
| File system | btrfs with `compress=zstd:3` and `noatime` |
| System | Linux 7.3.5, 64 bit |
| Build | rustc 1.99.0, release profile, thin LTO, 4 codegen units |
| EasyDB | 0.1.0, default options: 64 MB cache, every commit synced to disk |
| Date | 2026-12-27 |

## Method

- A record has 7 fields: `id`, `name`, `email`, `city`, `age`, `active` and a 50 character `note`. `email` is unique and `age` is indexed.
- Every call is timed on its own. p50, p95 and p99 are nearest-rank percentiles; with 20 calls, p99 is simply the slowest. A line stops after 5 seconds once it has 20 calls.
- "Per second" counts records, so 1000 per commit counts 1000. For groups, the times are per commit.
- Ids are read in a fixed scattered order over the whole collection.
- Warm means after earlier reads. With a million records the data is larger than EasyDB's cache, so many warm reads still go to the operating system.
- Cold means that EasyDB was just opened and Linux was told to drop the file from its cache, which `fincore` confirmed. The disk's own cache is not controlled.
- The unindexed lookup runs the same kind of question on a field with the same number of different values, and has to read every record.
- Recovery opens a copy of the files taken while a log of committed changes was waiting, which is what a killed process leaves.

## What to take from it

- Reading by id or by an index hardly depends on the size of the collection. A search without an index grows with it: about 1 ms for 1,000 records, 6 ms for 10,000, 60 ms for 100,000 and 0.7 to 1 second for a million. Index the fields you search by.
- Every commit waits for the disk, usually 1 to 3 ms here and sometimes far longer when the disk is busy. Save many records together with `addMany` or a transaction.
- More threads do not make writes faster. There is one writer at a time.
- Adding an index to a million records took 16 and 34 seconds, and other writes wait meanwhile.
- Recovery depends on the length of the log, which is emptied at about 32 MB, and not on the size of the database.

## Results

### 1,000 records

| Operation | Calls | Per second | p50 ms | p95 ms | p99 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Insert, 1000 per commit | 1 / 1 | 34,973 / 34,408 | 26.9 / 27.3 | 26.9 / 27.3 | 26.9 / 27.3 |
| Insert, 1 per commit | 500 / 500 | 384 / 757 | 0.905 / 1.0 | 7.2 / 2.2 | 33.5 / 2.9 |
| Insert, 1 per commit, 8 threads | 480 / 480 | 927 / 865 | 7.5 / 8.7 | 14.7 / 12.8 | 23.5 / 17.6 |
| Read by id, warm | 20,000 / 20,000 | 498,267 / 422,911 | 0.002 / 0.002 | 0.003 / 0.003 | 0.004 / 0.005 |
| Read by id, warm, 8 threads | 80,000 / 80,000 | 1,041,791 / 881,046 | 0.004 / 0.004 | 0.007 / 0.008 | 0.011 / 0.012 |
| Unique index lookup, warm | 20,000 / 20,000 | 187,875 / 169,883 | 0.004 / 0.005 | 0.007 / 0.008 | 0.010 / 0.021 |
| Same lookup by a field without index (full scan) | 100 / 100 | 939 / 1,044 | 1.0 / 0.931 | 1.4 / 1.2 | 1.5 / 1.3 |
| First 20 sorted by an indexed field | 5,000 / 5,000 | 42,277 / 38,621 | 0.020 / 0.021 | 0.034 / 0.035 | 0.038 / 0.071 |
| Update by id, 1 per commit | 500 / 500 | 1,455 / 891 | 0.622 / 0.937 | 1.2 / 2.2 | 1.4 / 3.3 |
| Update by id, 1000 per commit | 20 / 20 | 139,297 / 91,454 | 6.3 / 10.1 | 7.8 / 13.4 | 18.9 / 19.4 |
| Mixed: reads by id from 7 threads | 1,664,957 / 2,148,773 | 1,567,745 / 908,688 | 0.004 / 0.004 | 0.004 / 0.005 | 0.007 / 0.013 |
| Mixed: updates from 1 thread meanwhile | 500 / 500 | 471 / 211 | 1.5 / 4.3 | 4.7 / 8.6 | 6.6 / 10.8 |
| Delete by id, 1 per commit | 500 / 500 | 593 / 461 | 1.9 / 2.1 | 2.1 / 2.7 | 2.3 / 3.7 |
| Read by id, cold | 250 / 250 | 161,049 / 123,020 | 0.002 / 0.003 | 0.004 / 0.006 | 0.076 / 0.134 |

| Once per run | Result |
| --- | --- |
| First full scan, cold | 2.1 / 3.0 ms |
| Size with two indexes | 0.7 MB, 464 bytes per record |
| Building an index on `name` | 15.1 / 27.4 ms |
| Size of that index | 0.1 MB, 66 bytes per record |
| Full integrity check | 2.7 / 3.8 ms |
| Backup | 3.7 / 4.4 ms |
| Recovery, 23.0 MB log with 1,400 commits | 57.5 / 82.5 ms |
| Open after a normal stop | 23.8 / 45.1 ms |

### 10,000 records

| Operation | Calls | Per second | p50 ms | p95 ms | p99 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Insert, 1000 per commit | 10 / 10 | 18,556 / 15,199 | 43.8 / 52.0 | 90.0 / 95.4 | 90.0 / 95.4 |
| Insert, 1 per commit | 500 / 93 | 199 / 19 | 2.0 / 10.0 | 11.0 / 410 | 29.0 / 739 |
| Insert, 1 per commit, 8 threads | 480 / 480 | 124 / 42 | 40.5 / 67.5 | 200 / 771 | 361 / 2327 |
| Read by id, warm | 20,000 / 20,000 | 533,128 / 293,369 | 0.002 / 0.003 | 0.002 / 0.005 | 0.003 / 0.007 |
| Read by id, warm, 8 threads | 80,000 / 80,000 | 1,245,015 / 813,698 | 0.003 / 0.004 | 0.007 / 0.007 | 0.011 / 0.013 |
| Unique index lookup, warm | 20,000 / 20,000 | 241,596 / 159,797 | 0.004 / 0.006 | 0.006 / 0.010 | 0.007 / 0.013 |
| Same lookup by a field without index (full scan) | 100 / 100 | 202 / 172 | 4.9 / 5.7 | 5.8 / 7.2 | 6.1 / 7.7 |
| First 20 sorted by an indexed field | 5,000 / 5,000 | 53,983 / 37,862 | 0.018 / 0.024 | 0.025 / 0.036 | 0.029 / 0.047 |
| Update by id, 1 per commit | 500 / 500 | 191 / 184 | 2.0 / 2.3 | 10.7 / 12.0 | 41.4 / 29.4 |
| Update by id, 1000 per commit | 20 / 20 | 57,872 / 36,338 | 16.3 / 23.4 | 29.9 / 45.3 | 59.2 / 45.3 |
| Mixed: reads by id from 7 threads | 4,008,666 / 4,927,290 | 1,556,346 / 863,188 | 0.004 / 0.004 | 0.005 / 0.006 | 0.012 / 0.013 |
| Mixed: updates from 1 thread meanwhile | 500 / 500 | 194 / 88 | 2.7 / 5.9 | 11.8 / 26.6 | 21.8 / 54.8 |
| Delete by id, 1 per commit | 500 / 500 | 171 / 488 | 2.0 / 1.4 | 19.3 / 3.8 | 48.4 / 9.2 |
| Read by id, cold | 500 / 500 | 15,227 / 15,779 | 0.004 / 0.007 | 0.240 / 0.305 | 0.665 / 0.973 |

| Once per run | Result |
| --- | --- |
| First full scan, cold | 74.5 / 20.3 ms |
| Size with two indexes | 4.9 MB, 463 bytes per record |
| Building an index on `name` | 126.6 / 144.5 ms |
| Size of that index | 0.7 MB, 67 bytes per record |
| Full integrity check | 35.0 / 30.5 ms |
| Backup | 27.7 / 11.5 ms |
| Recovery, 23.0 MB log with 1,400 commits | 71.2 / 155.2 ms |
| Open after a normal stop | 39.2 / 136.1 ms |

### 100,000 records

| Operation | Calls | Per second | p50 ms | p95 ms | p99 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Insert, 1000 per commit | 100 / 100 | 28,941 / 21,435 | 28.7 / 44.5 | 56.1 / 63.0 | 81.4 / 77.9 |
| Insert, 1 per commit | 500 / 500 | 579 / 128 | 0.718 / 2.2 | 2.4 / 18.7 | 18.5 / 110 |
| Insert, 1 per commit, 8 threads | 480 / 480 | 1,269 / 139 | 6.0 / 38.0 | 10.7 / 117 | 11.9 / 437 |
| Read by id, warm | 20,000 / 20,000 | 420,643 / 208,601 | 0.002 / 0.004 | 0.004 / 0.007 | 0.006 / 0.009 |
| Read by id, warm, 8 threads | 80,000 / 80,000 | 1,174,894 / 562,035 | 0.004 / 0.004 | 0.008 / 0.010 | 0.014 / 0.043 |
| Unique index lookup, warm | 20,000 / 20,000 | 168,012 / 102,748 | 0.005 / 0.009 | 0.009 / 0.016 | 0.014 / 0.020 |
| Same lookup by a field without index (full scan) | 89 / 69 | 18 / 14 | 55.6 / 68.7 | 69.4 / 92.5 | 78.1 / 111 |
| First 20 sorted by an indexed field | 5,000 / 5,000 | 50,807 / 31,329 | 0.019 / 0.032 | 0.025 / 0.042 | 0.030 / 0.063 |
| Update by id, 1 per commit | 500 / 500 | 478 / 150 | 1.3 / 2.6 | 9.1 / 19.6 | 9.9 / 49.6 |
| Update by id, 1000 per commit | 20 / 20 | 28,272 / 4,992 | 20.0 / 143 | 61.5 / 569 | 62.5 / 1510 |
| Mixed: reads by id from 7 threads | 1,633,375 / 8,118,654 | 1,211,636 / 640,613 | 0.004 / 0.004 | 0.007 / 0.008 | 0.016 / 0.035 |
| Mixed: updates from 1 thread meanwhile | 500 / 500 | 371 / 39 | 2.3 / 6.2 | 4.4 / 107 | 5.8 / 336 |
| Delete by id, 1 per commit | 500 / 500 | 520 / 433 | 1.9 / 1.6 | 2.2 / 4.2 | 2.4 / 12.1 |
| Read by id, cold | 500 / 500 | 14,300 / 4,690 | 0.063 / 0.117 | 0.101 / 0.711 | 0.176 / 1.6 |

| Once per run | Result |
| --- | --- |
| First full scan, cold | 64.9 / 158.2 ms |
| Size with two indexes | 32.1 MB, 319 bytes per record |
| Building an index on `name` | 938.5 / 1734.4 ms |
| Size of that index | 6.8 MB, 67 bytes per record |
| Full integrity check | 199.2 / 359.9 ms |
| Backup | 37.3 / 64.4 ms |
| Recovery, 23.0 MB log with 1,400 commits | 108.4 / 131.7 ms |
| Open after a normal stop | 77.2 / 133.6 ms |

### 1,000,000 records

| Operation | Calls | Per second | p50 ms | p95 ms | p99 ms |
| --- | ---: | ---: | ---: | ---: | ---: |
| Insert, 1000 per commit | 1,000 / 1,000 | 20,072 / 23,385 | 32.3 / 36.0 | 111 / 69.6 | 345 / 121 |
| Insert, 1 per commit | 500 / 500 | 191 / 169 | 2.0 / 2.6 | 13.1 / 12.0 | 28.3 / 25.7 |
| Insert, 1 per commit, 8 threads | 480 / 480 | 175 / 204 | 33.2 / 35.5 | 84.9 / 63.7 | 199 / 104 |
| Read by id, warm | 20,000 / 20,000 | 193,912 / 17,035 | 0.004 / 0.009 | 0.007 / 0.248 | 0.013 / 0.965 |
| Read by id, warm, 8 threads | 80,000 / 80,000 | 81,170 / 215,130 | 0.007 / 0.008 | 0.029 / 0.026 | 0.377 / 0.661 |
| Unique index lookup, warm | 20,000 / 20,000 | 30,310 / 13,660 | 0.011 / 0.018 | 0.119 / 0.206 | 0.272 / 1.3 |
| Same lookup by a field without index (full scan) | 20 / 20 | 1 / 1 | 704 / 1002 | 1116 / 1180 | 1137 / 1542 |
| First 20 sorted by an indexed field | 5,000 / 5,000 | 25,371 / 22,644 | 0.039 / 0.038 | 0.043 / 0.048 | 0.066 / 0.125 |
| Update by id, 1 per commit | 500 / 500 | 149 / 408 | 2.2 / 2.0 | 20.5 / 5.6 | 42.1 / 8.3 |
| Update by id, 1000 per commit | 20 / 20 | 3,324 / 3,359 | 178 / 278 | 704 / 507 | 900 / 521 |
| Mixed: reads by id from 7 threads | 2,326,704 / 300,450 | 486,823 / 52,890 | 0.005 / 0.008 | 0.014 / 0.026 | 0.157 / 4.1 |
| Mixed: updates from 1 thread meanwhile | 500 / 500 | 105 / 88 | 5.0 / 9.9 | 28.6 / 23.6 | 54.7 / 46.5 |
| Delete by id, 1 per commit | 500 / 500 | 756 / 354 | 0.824 / 2.4 | 3.0 / 6.6 | 8.9 / 9.2 |
| Read by id, cold | 500 / 500 | 623 / 3,240 | 0.102 / 0.111 | 2.4 / 1.4 | 27.4 / 2.8 |

| Once per run | Result |
| --- | --- |
| First full scan, cold | 1330.9 / 1356.8 ms |
| Size with two indexes | 310.6 MB, 310 bytes per record |
| Building an index on `name` | 16075.8 / 33608.6 ms |
| Size of that index | 70.3 MB, 70 bytes per record |
| Full integrity check | 3849.4 / 5468.5 ms |
| Backup | 781.5 / 654.9 ms |
| Recovery, 14.8 MB log with 900 commits | 828.5 / 73.4 ms |
| Open after a normal stop | 4.8 / 0.7 ms |
