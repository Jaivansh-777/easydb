# Query execution

From a sentence or a JSON query to records. The code is in `query/` and `exec.rs`. The language itself is described in [Query language](../QUERY_LANGUAGE.md).

## Read path

![Two input forms become one statement, which uses one of three access paths. Every record is filtered again](diagrams/read-path.svg)

1. **Two forms, one statement.** A lexer and a recursive descent parser read EasyQuery. `query/json.rs` reads the structured form of the SDK. Both produce the same `Statement`. The parser does not use AI: a sentence has one meaning or is an error with a position and a hint. Parameters become values and never pass through the parser.
2. **Rights** are checked on the statement, before the database is touched.
3. **Binding** matches literals to the schema, so that `joined is after "2026-01-01"` compares dates if `joined` is a date field.
4. **An access path** is chosen, records are read, and the full filter is applied to each one. An index only decides which records are looked at. If it were chosen badly, the answer would be slower, not different. A test with random queries compares answers with and without indexes.
5. **Results** hold up to `maxRows` records. `hasMore` says whether there are more, `plan` names the access path and `scanned` counts the records read.

## Choosing an access path

There is no cost-based optimiser and there are no statistics. The first rule that applies wins:

| Order | Condition in the filter | Access |
| --- | --- | --- |
| 1 | An exact id | One lookup |
| 2 | Equality on a unique field | Index |
| 3 | Equality on an indexed field | Index |
| 4 | A range with two ends on an indexed field | Index range |
| 5 | A range with one end on an indexed field | Index range |
| 6 | Anything else | Read every record |

A condition counts only if it must hold: it stands alone or is joined with `and` at the top level. The following do not use an index: `or`, `not`, `contains`, `starts with`, `ends with`, `is one of`, and fields inside objects. Only one index is used for a query.

Consequences worth knowing:

- An index on a field with few different values, such as `active`, can be slower than reading everything, and EasyDB will still use it.
- If two indexes have the same rank, the first one in the catalog is used, even if the other would match fewer records.

To see the choice, look at `plan` in the result of `easydb query --json`, or below a result in the playground.

## Sorting and paging

- Without a sort, records come in id order. That is the order in which they were added, unless you choose the ids.
- A query with a limit that would need a full scan and is sorted by one indexed field reads that index in order and stops early. So does a range that is sorted by its own field.
- Every other sort collects all matches in memory first. So does a range without a sort, because an index range is not in id order.
- Records with equal values come in id order, or in reverse id order if the last sort key is descending.
- Without a sort, the SDK continues a page after the last id. That stays correct while records are added or removed. With a sort it uses an offset, and changes in between can move records across pages.

## Changing records

- **Add** applies defaults, converts and checks types, checks unique fields through their index, then writes the record and all its index entries.
- **Update and delete** collect every matching record in memory first, then change them. A change can therefore never affect which records are visited.
- **Adding or changing a field** checks every record of the collection, rewrites those that need a default or a conversion, and builds the index, in one transaction.
- **A failed step** undoes the whole request.
- An empty value is not a duplicate: several records may lack a unique field.

## Limits and failure modes

| Limit | Value | When it is reached |
| --- | --- | --- |
| Time for a read | 10 seconds, `queryTimeoutMs` | `TIMEOUT`, checked every 256 records |
| Records in a result | 1,000, `maxRows` | `hasMore` is true |
| Query text | 20,000 characters | `QUERY_ERROR` |
| Nesting | 32 levels | Refused |
| Operations in a batch | 1,000 | Refused |

- Changes have no time limit. An update by a filter without an index reads the whole collection while other writers wait.
- Large sorts and large updates use memory in proportion to the matches. There is no spill to disk.
- There are no joins, sums, groups or full-text ranking.
