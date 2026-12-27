# Questions

**Is this AI?**
No. Queries follow a [fixed grammar](QUERY_LANGUAGE.md). They work offline and always mean the same thing.

**Is it built on SQLite or another database?**
No. The [storage engine](architecture/STORAGE_ENGINE.md) is part of this project.

**Can I use it for a client's website?**
It has the pieces: recovery, backups, limited keys. But it is version 0.1 and has never run in production. For data you cannot afford to lose, use an established database today. If you try EasyDB, make daily backups and test a restore.

**How much data can it hold?**
It was measured with up to a million small records, about 310 MB. Reads by id and by index stay fast at that size. Anything that has to read a whole collection takes a second or more. [Results](BENCHMARKS.md)

**Does it work on Vercel or other serverless hosting?**
The database does not: it needs a machine with a disk that stays. Your website can run there and connect to EasyDB on a server through HTTPS.

**Do I need a schema?**
No. Add one when you know what your data looks like. It catches mistakes, and indexes make searches fast.

**How do I join two collections?**
You cannot. Store the id of one record in the other and make two calls, or keep the related data inside the record.

**I lost my admin key.**
On the machine that runs EasyDB you do not need it: run `easydb open` in the database's folder. For a new key, run `easydb keys create me --admin` there, then revoke the old one.

**It says the database is already open.**
Another EasyDB is using the folder. Run `easydb stop`.

**Why does `add customer` create `customers`?**
Collections usually have plural names, and both words reach the same one.

**Why is a very long number refused?**
Computers round numbers above 9,007,199,254,740,991. EasyDB refuses instead of changing your data. Save it as text, in quotes.
