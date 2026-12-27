# Security model

What EasyDB defends against, what it does not, and which test shows it. For practical advice, read [Running EasyDB safely](../SECURITY.md).

EasyDB 0.1 has had no outside security review. This page is the maintainers' own analysis.

## What is protected

1. The records in a database.
2. API keys and the right to manage the database.
3. The integrity of the data files.

## Who is trusted

| Party | Trust |
| --- | --- |
| The operating system user that runs EasyDB, and root | Full. They can read the files, so EasyDB cannot protect against them |
| Holder of an admin key, or a signed-in dashboard | Full control over data, keys, settings and backups |
| Holder of a limited key | Only the collections and actions of that key |
| Other users of the same machine | None. They can reach the ports, but not the files |
| Anyone who can reach the ports | None without a key |
| A website open in the same browser as the dashboard | None |
| A backup file | None. It is treated as hostile input |

## How a request is checked

Every request to `/v1` passes the same steps, in this order:

1. **Which port?** The API port accepts only `Authorization: Bearer` with a key or the local token. The dashboard port accepts only its session cookie together with the header `X-EasyDB-Dashboard: 1`.
2. **Who is it?** The key's id finds the stored hash, which is compared in constant time. The result is a `Principal` with its rights.
3. **Limits.** A key has a number of requests per minute. Wrong keys are counted per address.
4. **Parse.** The body has a size limit. The query becomes a `Statement`.
5. **May it?** The right for the statement's collection is checked. A change with a filter other than an id also needs `read`. Managing collections, keys, settings and backups needs an admin.
6. **Run.** The engine enforces limits on records, nesting, results and read time.

The API key itself is never stored. It has 192 random bits, so a fast hash is enough. The secret in `server.json` is a different one: it belongs to the running server, gives full access and is gone after the next start.

## Threats and answers

| Threat | Answer | Tested in |
| --- | --- | --- |
| Someone on the network connects | EasyDB listens on 127.0.0.1 unless you change it. Every route except `/health`, the sign-in and the dashboard's own files needs a login | `server/tests/api.rs` |
| Guessing a key | 192 random bits. Wrong keys are limited to 20 per minute per address, and never lock out a correct key | `api.rs` |
| Stealing the key database | Only SHA-256 hashes are stored | `api.rs` |
| A limited key does more than allowed | Checked for every statement, also inside batches and EasyQuery. Filters need `read`, because a match reveals content. Errors do not name collections the key cannot see | `api.rs` |
| Query injection | Parameters are values and never become query text | `engine/tests/language.rs` |
| Another website uses the dashboard login | The cookie is `SameSite=Strict` and `HttpOnly`, and requests need a header that other sites cannot send. The dashboard port never allows other origins | `api.rs` |
| Scripts injected into the dashboard | Stored values are shown as text. A content security policy allows only EasyDB's own scripts | `dashboard/test` |
| An admin key placed in a web page | Refused when the request comes from a browser page | `api.rs` |
| Very large or slow requests | Limits on request size, batch size, nesting, record size, rows, read time and requests per key | `api.rs`, `engine/tests/database.rs` |
| A damaged or crafted backup | Every page, tree, record, schema and index is checked before anything changes. A refused file leaves the data as it was | `engine/tests/regressions.rs` |
| A backup name that points elsewhere | Only names in EasyDB's own form are accepted | `api.rs` |
| Stored text that controls the terminal | Control characters are removed from command line tables | `cli/tests/cli.rs` |
| Other local users read the files | The data folder is mode 0700; data, backups and `server.json` are 0600 on Linux and macOS | `api.rs` |

## Known limitations

- **No HTTPS.** On a network, keys and data are readable unless you put an HTTPS proxy in front.
- **No encryption on disk.** Anyone who gets the disk or a backup can read it.
- **A checksum is not a signature.** CRC-32 finds accidents. Someone who can write the files can change data without being noticed.
- **Browsers share cookies between ports.** Another program that serves pages on the same host name, such as a development server on `127.0.0.1`, receives the dashboard's cookie from your browser. Do not run web servers you do not trust next to the dashboard while you are signed in.
- **A flood can slow EasyDB down.** There is no limit on open connections and no timeout for clients that send slowly. If untrusted machines can connect, use a proxy that has both.
- **Changes have no time limit.** Only reads stop after `queryTimeoutMs`. Changing or deleting by a filter that is not indexed reads the whole collection, and other writers wait. Give `update` and `delete` together with `read` only to apps you trust.
- **Restoring loads the whole file into memory**, and a restore needs several times the size of the backup for a moment. Only an admin can do it.
- **A `create` key can test unique values**, because a duplicate is refused.
- **Sessions last 12 hours.** They end when EasyDB restarts, when you sign out or when their key is revoked.
- **The audit trail can be changed** by anyone who can write the files. It records changes to keys, schemas, settings and backups, not reads and not changes to records.
- **No outside code is sandboxed.** Dependencies are pinned by `Cargo.lock` and `package-lock.json`.
- **Windows** gets no file permissions from EasyDB, and is untested.
