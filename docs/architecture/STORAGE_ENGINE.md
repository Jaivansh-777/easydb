# Storage engine

What is on disk, and which rules keep it correct. The code is in `pager.rs`, `btree.rs`, `encode.rs` and `catalog.rs`.

## Files

| File in `easydb-data` | Content |
| --- | --- |
| `data.edb` | All records, indexes and schemas |
| `wal.log` | The newest commits, not yet copied into `data.edb` |
| `lock` | Prevents two programs from opening the same data |
| `system/` | API keys and the audit trail, in the same format |
| `backups/` | Backups made in the dashboard |
| `server.json` | How the command line reaches the running server |
| `server.log` | Output of a server started in the background |

`data.edb` and `wal.log` belong together and carry the same id. Never copy or delete only one: EasyDB refuses to open a pair that does not match, or a data file whose log is missing. Use `easydb backup`, which is safe while EasyDB runs. A backup is one complete file and needs no log.

## Pages, cells and the log

![Byte layout of the data file, a page, its cells and the write-ahead log](diagrams/storage-files.svg)

The data file is a row of 8 KB pages. Widths in the drawing are not to scale.

- **Page 0 is the header.** After the 16 common bytes it holds a magic number, the page size, the number of pages, the start and length of the free list, the last transaction number and the log id.
- **Page 1 is the root of the catalog.** A tree keeps its root page for life: when the root splits, its content moves to new pages. Nothing that points to a tree ever has to be updated.
- **Checksums** are CRC-32, set when a page is committed and verified when it is read from disk. They find accidents, not manipulation.
- **A checksum is not enough.** A page read from disk is also checked for structure: its type is known, and its cells stay inside the page. Later code can rely on that. The check happens once, when the page enters the cache.
- **Overflow pages** hold values larger than 1,800 bytes, so that a leaf always has room for several entries.
- **Free pages** form a list and are reused. The file does not shrink by itself. To get a smaller file, see [Limits](#limits).

A log batch repeats every changed page in full, with the header page. This makes recovery a plain copy and repairs pages that were written only halfway. The price is write amplification: a change of a few bytes writes several 8 KB pages.

## Trees

![The catalog tree points to a record tree and to index trees. Large values continue in overflow pages](diagrams/storage-trees.svg)

- **The catalog** has one entry for each collection: its record count, whether it is strict, its fields, and the root pages of its trees.
- **The record tree** maps an id to the encoded record.
- **Each index** is a separate tree. Its key is the encoded value followed by the record's id, and its value is empty. Equal values are therefore different keys, and a lookup is a short range scan.
- **Index entries lead to ids, not to pages.** Reading through an index costs a second lookup in the record tree. In return, a record can move without touching its indexes.

Values are encoded so that comparing bytes gives the same order as comparing values: empty, false, true, numbers, dates, text. Lists and objects are not indexed, and only top-level fields can have an index.

A full page splits by size. When the new entry goes to the right end of a tree, the old page stays full, so records that arrive in order fill their pages well. A page that falls below a quarter is merged with a neighbour if both fit into one. Leaves have no links to each other: a scan walks down from the root, at the cost of revisiting parents.

Generated ids start with the time in milliseconds, then 80 random bits, so new records go to the end of the tree and come out in the order they were added. If the computer's clock is set back and EasyDB is restarted, records added after that sort before the newest old ones until the clock has caught up.

## Page cache

Pages are found in this order: committed pages that are only in the log, then the cache, then the file. The cache has 16 parts, each with its own lock and a clock that decides what to drop. Its size is `cacheMb`, 64 MB by default. Logged pages are kept in memory outside the cache until the next checkpoint, about 8 MB at the usual limit of 1,000 pages. One large transaction can exceed that, because all its pages stay in memory until it ends.

## Invariants

`easydb check` verifies these for the whole file, and a restore runs the same check on a backup before it changes anything:

- Every page read from disk has the right checksum and a valid structure.
- Keys in a tree are in strict order and inside the range of their parent.
- Each page is used exactly once: in one tree, one overflow chain, the free list, or as the header.
- Each index has exactly the entries that its records require.
- Unique fields hold no duplicate.
- Every record fits its schema, and the record count in the catalog is right.

## Failure modes

| What happens | What EasyDB does |
| --- | --- |
| A page fails its checksum or structure check | The request fails with an internal error. Other pages stay readable |
| A write or sync fails, or the disk is full | All writes stop until a restart. Reads continue. See [Disk errors](TRANSACTIONS_AND_RECOVERY.md#disk-errors) |
| `data.edb` or `wal.log` is missing, cut short or from another copy | EasyDB refuses to open and says why |
| The folder is already open in another process | Refused |

EasyDB cannot repair a damaged page. The answer is a backup.

## Limits

| | |
| --- | --- |
| Record | 4 MB |
| Id | 200 bytes |
| Indexed text | 766 bytes or less, depending on content |
| Fields in a schema or record | 200 |
| Nesting | 32 levels |
| File size | 32 TB in theory. The largest tested is about 310 MB, with a million records |

- Space of deleted records is reused but not returned to the file system. There is no command that compacts a file, and a backup copies free pages too.
- The file format may change before 1.0, and there is no upgrade tool yet.
- The formats assume the operating system's file locks work. Network file systems were not tested.
