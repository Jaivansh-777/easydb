# Trade-offs

The design decisions of EasyDB, with the reason for each and what it costs.

## In short

EasyDB is built for one small server with one app or a few. Where simple and fast were in conflict, simple won:

| Choice | Alternative | Why not | What it costs |
| --- | --- | --- | --- |
| Whole pages in the log | A log of logical changes | Recovery would need undo or careful ordering, and could not repair a torn page | Several 8 KB pages for a small change |
| One writer | Many writers with locks or conflict checks | Deadlocks or retries that every app must handle | Writes do not use more than one core |
| Readers share a lock with publishing | Several versions of each page | Needs cleanup of old versions and more bookkeeping | A slow read can delay a commit, and new reads behind it |
| Rules choose the index | A cost-based optimiser with statistics | Hard to predict and to test | Sometimes the wrong index |
| B+ trees updated in place | A log-structured merge tree | Needs background merging, and reads look in several places | More random writes at a checkpoint |
| One file format of our own | Building on an existing engine | The project exists to implement one | Far less proven than any established database |

The last row matters most. For data you cannot afford to lose, an established database is the better choice today.

## Decisions

1. **Whole pages in the log.** Recovery is a plain copy and repairs half-written pages. Cost: a small change writes several 8 KB pages.
2. **One writer at a time.** Transactions are serializable without conflicts or retries. Cost: write speed does not grow with more threads.
3. **Readers block publishing, not writing.** A reader holds a shared lock, so each read sees one state. Cost: a slow read delays the end of a commit, which is why reads have a time limit.
4. **Stop writing after a disk error.** After a failed write or sync nobody knows what was stored. Reads continue; a restart recovers the committed state.
5. **Damage in the middle of the log is an error.** A torn last write is dropped silently, because it was never confirmed. A bad batch with a good one after it means confirmed data was damaged, so opening fails and says so.
6. **EasyQuery is a small grammar.** No AI, no guessing. A sentence either parses one way or returns an error with a hint.
7. **Singular and plural reach the same collection.** `add customer` and `show customers` are natural together. Only EasyQuery does this; the API uses exact names.
8. **`update` and `delete` need `where` or `all`.** Forgetting a filter should not cost all data.
9. **Numbers are 64-bit floats, like JavaScript.** Whole numbers beyond 2^53 are refused, not rounded. Long ids and phone numbers belong in text.
10. **SHA-256 for API keys.** Keys hold 192 random bits, so guessing is hopeless and a slow password hash would only slow every request.
11. **Admin keys are refused from web pages.** A request with an `Origin` header and an admin key gets an error, even from an allowed site.
12. **The SDK is `@easydb/client`, marked private.** The npm name `easydb` belongs to someone else. The final public name is open.
13. **The dashboard is built into the program.** One file to install, and no separate web server.
14. **Next.js static export.** The brief asked for Next.js; the export needs no Node on the server.
15. **Dates are a real type.** They sort and compare correctly. JSON has no dates, so they are sent as `{"$date": "..."}` and returned as ISO text.
16. **Pages are checked when they are read, not only their checksum.** A checksum can be right on a page that EasyDB did not write, for example in a crafted backup. Checking once, on reading from disk, keeps the rest of the code simple and fast.
17. **The log and the data file carry the same id.** Mixing files from two copies is refused. Before, it could combine two databases without a word.
18. **MIT license.** Short, well known, and compatible with every dependency. Apache-2.0 would add a patent grant; it can be offered as a second choice later, but only while all contributors agree.
19. **EasyDB prints 127.0.0.1, not localhost.** `localhost` can also mean `::1`, where another program could be waiting for a key.
