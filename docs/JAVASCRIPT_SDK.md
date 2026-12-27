# JavaScript SDK

For Node 18 or newer and other runtimes with `fetch`. It works with `import` and `require`, includes TypeScript types and has no dependencies.

> Use it on your server. A key inside a web page can be read by every visitor. [More](SECURITY.md)

## Install

The SDK is not on npm, and the npm package `easydb` is an unrelated project. Install from the EasyDB folder:

```sh
npm install ./path/to/easydb/sdk/js
```

## Connect

```js
import { EasyDB } from "@easydb/client";

const db = new EasyDB({
  url: "http://127.0.0.1:8081",
  apiKey: process.env.EASYDB_API_KEY,
  timeout: 15000, // milliseconds, optional
});
```

The address is the one that `easydb status` shows as **API**. It is port 8081 unless that was taken when the database was created.

## Records

```js
const customers = db.collection("customers");

const c = await customers.add({ name: "Rahul", joined: new Date() });
await customers.addMany([{ name: "A" }, { name: "B" }]); // up to 1000, all or none
await customers.find(c.id).get();                        // the record, or null
await customers.find(c.id).update({ city: "Hisar", "address.pin": 125001, notes: undefined });
await customers.find(c.id).delete();
```

In an update, a dotted name reaches inside an object, and `undefined` removes a field. Updating or deleting a record that does not exist is an error.

Send dates as `Date`. They come back as ISO text such as `"2026-01-31T00:00:00.000Z"`.

## Queries

```js
await customers.where("age", ">", 18).where("city", "is", "Sirsa").sort("name").limit(20).get();
await customers.where({ or: [{ field: "vip", op: "is", value: true }, { field: "visits", op: ">=", value: 10 }] }).get();
await customers.get();
await customers.select("name", "address.city").all();
await customers.where("active", "is", true).count();
await customers.sort("age", "desc").first();
```

Comparisons: `is`, `is not`, `>`, `>=`, `<`, `<=`, `contains`, `does not contain`, `starts with`, `ends with`, `is one of`, `is not one of`.

- `get()` returns up to your limit, or the server's maximum (1000 unless changed).
- `all()` returns everything, in several requests if needed. Changes made in between can show up.
- Each step returns a new query, so you can keep one and build on it.

### Pages

```js
let after;
do {
  const page = await customers.page({ size: 50, after });
  show(page.records);
  after = page.next; // null on the last page
} while (after !== null);
```

### Change many records

```js
await customers.where("plan", "is", "old").update({ plan: "basic" }); // how many changed
await customers.where("spam", "is", true).delete();
```

## Several changes together

```js
await db.batch((b) => {
  b.collection("orders").add({ customer: c.id, total: 500 });
  b.collection("customers").update(c.id, { lastOrder: new Date() });
});
```

Either everything is saved or nothing is. Two visitors may still both read an old value and then write. A unique field is the simplest protection: see how the [restaurant example](../examples/restaurant-booking/server.js) prevents double bookings.

## EasyQuery

```js
const r = await db.query("show customers where name is :name", { name: input });
r.records;
```

Put user input in the second argument, never in the text. [The language](QUERY_LANGUAGE.md)

## Collections and schema

These need an admin key.

```js
await db.createCollection("customers", {
  strict: true, // refuse fields that are not listed
  fields: [
    { name: "email", type: "string", required: true, unique: true },
    { name: "age", type: "number", indexed: true },
    { name: "joined", type: "date", default: "now" },
  ],
});
await db.collection("customers").setField({ name: "city", type: "string" });
await db.collection("customers").setStrict(false);
await db.collection("customers").removeField("city"); // only while strict is off
await db.collection("customers").info();
await db.collections();
await db.dropCollection("customers");
```

Types: `any`, `string`, `number`, `boolean`, `date`, `array`, `object`. Index the fields you filter or sort by most.

## Errors

Every failure is an `EasyDBError` with a `code`:

```js
try {
  await customers.add({ email });
} catch (e) {
  if (e.code === "UNIQUE_VIOLATION") return "This email is already registered";
  throw e;
}
```

| Code | Meaning |
| --- | --- |
| `VALIDATION_ERROR` | The data does not fit the schema |
| `UNIQUE_VIOLATION` | Another record already has this value or id |
| `RECORD_NOT_FOUND`, `COLLECTION_NOT_FOUND` | It does not exist |
| `QUERY_ERROR` | A mistake in EasyQuery. `position` says where |
| `BAD_REQUEST` | A mistake in the call |
| `UNAUTHORIZED` | The key is wrong or revoked |
| `FORBIDDEN` | The key may not do this |
| `RATE_LIMITED` | Too many requests |
| `TIMEOUT` | The server stopped a slow query |
| `CLIENT_TIMEOUT` | No answer in time. A change may still have been saved |
| `CONNECTION_FAILED` | EasyDB cannot be reached |

The SDK never repeats a request by itself, because a repeated `add` could save twice. To retry safely, choose the `id` yourself: a second attempt then fails with `UNIQUE_VIOLATION`.
