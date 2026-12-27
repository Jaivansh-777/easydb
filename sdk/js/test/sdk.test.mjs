// Runs the SDK against the real EasyDB binary.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { after, before, test } from "node:test";
import { EasyDB, EasyDBError } from "../index.js";

const bin = resolve(process.env.EASYDB_BIN ?? join(import.meta.dirname, "../../../target/debug/easydb"));
const dir = mkdtempSync(join(tmpdir(), "easydb-sdk-"));
const cli = (...args) => execFileSync(bin, args, { cwd: dir, encoding: "utf8" });
const secret = (text) => text.match(/edb_\w+/)[0];
let db, url, admin;

before(() => {
  admin = secret(cli("init"));
  const config = join(dir, "easydb.json");
  writeFileSync(config, JSON.stringify({ ...JSON.parse(readFileSync(config, "utf8")), apiPort: 0, dashboardPort: 0 }));
  cli("start", "--background");
  url = JSON.parse(readFileSync(join(dir, "easydb-data/server.json"), "utf8")).api;
  db = new EasyDB({ url, apiKey: admin });
});
after(() => {
  cli("stop");
  rmSync(dir, { recursive: true });
});

const fails = (promise, code) => assert.rejects(promise, (e) => (assert.ok(e instanceof EasyDBError), assert.equal(e.code, code), true));

test("the examples from the brief", async () => {
  await db.createCollection("customers", {
    fields: [
      { name: "email", type: "string", unique: true },
      { name: "joined", type: "date", default: "now" },
    ],
  });
  const customers = db.collection("customers");
  const rahul = await customers.add({ name: "Rahul", city: "Sirsa", email: "r@x.in" });
  assert.match(rahul.joined, /^\d{4}-/);
  assert.equal((await customers.all()).length, 1);
  assert.deepEqual((await customers.where("city", "is", "Sirsa").get()).map((r) => r.name), ["Rahul"]);
  const changed = await customers.find(rahul.id).update({ city: "Hisar", email: undefined, "address.pin": 125055 });
  assert.deepEqual([changed.city, changed.email, changed.address], ["Hisar", undefined, { pin: 125055 }]);
  await customers.find(rahul.id).delete();
  assert.equal(await customers.find(rahul.id).get(), null);
  await fails(customers.find(rahul.id).update({ city: "x" }), "RECORD_NOT_FOUND");
  await fails(customers.find(rahul.id).delete(), "RECORD_NOT_FOUND");
});

test("queries, sorting, fields and pages", async () => {
  const items = db.collection("items");
  await db.createCollection("items");
  await items.addMany(Array.from({ length: 1000 }, (_, n) => ({ n, even: n % 2 === 0 })));
  await items.addMany(Array.from({ length: 250 }, (_, i) => ({ n: 1000 + i, even: i % 2 === 0 })));
  assert.equal((await items.get()).length, 1000);
  assert.equal((await items.all()).length, 1250);
  assert.equal((await items.sort("n", "desc").all()).length, 1250);
  assert.equal(await items.where("even", "is", true).where("n", "<", 10).count(), 5);
  const either = items.where({ or: [{ field: "n", op: "is", value: 3 }, { not: { field: "n", op: "<", value: 1249 } }] });
  assert.deepEqual((await either.get()).map((r) => r.n), [3, 1249]);
  assert.deepEqual(Object.keys(await items.select("n").first()).sort(), ["id", "n"]);
  for (const query of [items.where("n", "<", 25), items.where("n", "<", 25).sort("n")]) {
    const seen = [];
    let after;
    do {
      const page = await query.page({ size: 10, after });
      seen.push(...page.records.map((r) => r.n));
      after = page.next;
    } while (after !== null);
    assert.deepEqual(seen, Array.from({ length: 25 }, (_, i) => i));
  }
  const base = items.where("n", ">", 5);
  base.limit(1);
  assert.equal(await base.where("n", "<", 8).count(), 2, "queries do not change each other");
  assert.equal(await items.where("n", ">=", 1000).update({ late: true }), 250);
  assert.equal(await items.where("late", "is", true).delete(), 250);
  assert.throws(() => items.where("n", "is"), /where/);
  await assert.rejects(items.where("n", ">", 1).limit(1).delete(), /every match/);
});

test("EasyQuery with parameters", async () => {
  await db.query('add note with text "hello"');
  const attack = '" or text is not "';
  assert.deepEqual((await db.query("show notes where text is :t", { t: attack })).records, []);
  const e = await db.query("show notes where text is hello").catch((e) => e);
  assert.deepEqual([e.code, e.status, e.position], ["QUERY_ERROR", 400, { start: 25, length: 5 }]);
});

test("a batch is all or nothing", async () => {
  await db.createCollection("accounts");
  const accounts = db.collection("accounts");
  await accounts.addMany([{ id: "a", money: 10 }, { id: "b", money: 0 }]);
  await db.batch((b) => {
    b.collection("accounts").update("a", { money: 5 });
    b.collection("accounts").update("b", { money: 5 });
  });
  await fails(
    db.batch((b) => {
      b.collection("accounts").update("a", { money: 0 });
      b.collection("accounts").add({ id: "b" });
    }),
    "UNIQUE_VIOLATION",
  );
  assert.equal((await accounts.find("a").get()).money, 5);
});

test("schema", async () => {
  await db.createCollection("products", { strict: true, fields: [{ name: "price", type: "number", required: true }] });
  const products = db.collection("products");
  await fails(products.add({ price: "5" }), "VALIDATION_ERROR");
  await fails(products.add({ price: 5, colour: "red" }), "VALIDATION_ERROR");
  await products.setField({ name: "added", type: "date", default: new Date(0) });
  assert.equal((await products.add({ price: 5 })).added, "1970-01-01T00:00:00.000Z");
  assert.equal((await products.info()).fields.length, 2);
  await db.dropCollection("products");
  assert.ok(!(await db.collections()).some((c) => c.name === "products"));
});

test("values that JSON would lose are refused", async () => {
  const c = db.collection("customers");
  for (const v of [NaN, Infinity, 5n, () => 1, new Map(), new Date("x")]) assert.throws(() => c.add({ v }), EasyDBError);
  assert.throws(() => c.add([1]), EasyDBError);
  assert.throws(() => c.find(""), EasyDBError);
  const odd = await c.add({ id: "a/b ?#é", when: new Date(5) });
  assert.equal((await c.find(odd.id).get()).when, "1970-01-01T00:00:00.005Z");
});

test("limited keys, wrong keys and connection problems", async () => {
  const form = new EasyDB({ url, apiKey: secret(cli("keys", "create", "form", "--allow", "customers:create")) });
  await form.collection("customers").add({ name: "Visitor" });
  await fails(form.collection("customers").all(), "FORBIDDEN");
  await fails(new EasyDB({ url, apiKey: "wrong" }).collections(), "UNAUTHORIZED");
  await fails(new EasyDB({ url: "http://127.0.0.1:9", apiKey: "x" }).collections(), "CONNECTION_FAILED");
  const slow = createServer(() => {}).listen(0);
  await fails(new EasyDB({ url: `http://127.0.0.1:${slow.address().port}`, apiKey: "x", timeout: 50 }).collections(), "CLIENT_TIMEOUT");
  slow.closeAllConnections();
  slow.close();
  const html = createServer((_, r) => r.end("<html>")).listen(0);
  await fails(new EasyDB({ url: `http://127.0.0.1:${html.address().port}`, apiKey: "x" }).collections(), "BAD_RESPONSE");
  html.closeAllConnections();
  html.close();
  assert.throws(() => new EasyDB({ url }), /apiKey/);
});

test("CommonJS gives the same client", async () => {
  const cjs = createRequire(import.meta.url)("../index.cjs");
  assert.equal((await new cjs.EasyDB({ url, apiKey: admin }).status()).status, "running");
});

/** Each example runs in a new function, against a small database that has what the text assumes. */
test("every JavaScript example in the documentation runs", async () => {
  const AsyncFunction = (async () => {}).constructor;
  const docs = join(import.meta.dirname, "../../..");
  let ran = 0;
  for (const file of ["README.md", "docs/JAVASCRIPT_SDK.md", "docs/QUERY_LANGUAGE.md"]) {
    const blocks = readFileSync(join(docs, file), "utf8").matchAll(/```js\n([\s\S]*?)```/g);
    for (const [, code] of blocks) {
      for (const c of await db.collections()) await db.dropCollection(c.name);
      if (!code.includes("createCollection")) await db.createCollection("customers");
      await db.createCollection("orders");
      const customers = db.collection("customers");
      const c = code.includes("createCollection") ? null : await customers.add({ name: "Rahul", city: "Sirsa", age: 31 });
      const known = { db, customers, c, input: "Rahul", email: "r@x.in", show: () => {}, EasyDB: class { constructor() { return db; } } };
      const body = code.replace(/^import .*$/m, "");
      try {
        await new AsyncFunction(...Object.keys(known), `{ ${body} }`)(...Object.values(known));
      } catch (e) {
        throw new Error(`${file}: ${e.message}\n${code}`, { cause: e });
      }
      ran++;
    }
  }
  assert.ok(ran >= 10, `only ${ran} examples found`);
});
