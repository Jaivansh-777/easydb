"use strict";
// Generated from index.js by build.mjs. Do not edit.
// EasyDB client for JavaScript. No dependencies; needs fetch (Node 18 or newer).

/** Every failure from the client or the server. `code` is stable; `message` is for people. */
class EasyDBError extends Error {
  constructor(message, { code = "ERROR", status, hint, position, cause } = {}) {
    super(hint ? `${message} (${hint})` : message, cause === undefined ? undefined : { cause });
    this.name = "EasyDBError";
    this.code = code;
    this.status = status;
    this.hint = hint;
    this.position = position;
  }
}

const bad = (message) => new EasyDBError(message, { code: "BAD_REQUEST" });
const isPlain = (v) => v !== null && typeof v === "object" && !Array.isArray(v) && !(v instanceof Date);
const part = (text, what) => {
  if (typeof text !== "string" || text === "" || text === "." || text === "..") throw bad(`${what} must be non-empty text`);
  return encodeURIComponent(text);
};

/** Turns dates into EasyDB dates and refuses values that JSON would silently drop or change. */
function encode(v, at = "value") {
  if (v === null || typeof v === "string" || typeof v === "boolean") return v;
  if (typeof v === "number") {
    if (!Number.isFinite(v)) throw bad(`${at} is ${v}, which cannot be stored`);
    return v;
  }
  if (v instanceof Date) {
    if (Number.isNaN(v.getTime())) throw bad(`${at} is not a valid date`);
    return { $date: v.toISOString() };
  }
  if (Array.isArray(v)) return v.map((x, i) => encode(x, `${at}[${i}]`));
  if (typeof v === "object") {
    const proto = Object.getPrototypeOf(v);
    if (proto !== null && Object.getPrototypeOf(proto) !== null) throw bad(`${at} is a ${v.constructor?.name ?? "special object"}, which cannot be stored`);
    // A field set to undefined is left out, as in JSON.
    return Object.fromEntries(Object.entries(v).filter(([, x]) => x !== undefined).map(([k, x]) => [k, encode(x, k)]));
  }
  throw bad(`${at} is a ${typeof v}, which cannot be stored`);
}

const record = (v) => {
  if (!isPlain(v)) throw bad("A record must be an object with fields");
  return encode(v);
};

class EasyDB {
  #url;
  #apiKey;
  #timeout;
  #fetch;

  constructor({ url, apiKey, timeout = 15_000, fetch = globalThis.fetch } = {}) {
    if (!url || !/^https?:\/\//.test(url)) throw bad('url is needed, for example "http://127.0.0.1:8081"');
    if (!apiKey) throw bad("apiKey is needed. Create one in the dashboard or with: easydb keys create");
    if (!(timeout > 0)) throw bad("timeout must be a number of milliseconds above zero");
    if (typeof fetch !== "function") throw bad("This JavaScript runtime has no fetch. Use Node 18 or newer");
    this.#url = url.replace(/\/+$/, "");
    this.#apiKey = apiKey;
    this.#timeout = timeout;
    this.#fetch = fetch;
  }

  async #request(method, path, body) {
    let res, text;
    try {
      res = await this.#fetch.call(globalThis, `${this.#url}/v1${path}`, {
        method,
        headers: { authorization: `Bearer ${this.#apiKey}`, ...(body === undefined ? {} : { "content-type": "application/json" }) },
        body: body === undefined ? undefined : JSON.stringify(body),
        signal: AbortSignal.timeout(this.#timeout),
        redirect: "error",
      });
      text = await res.text();
    } catch (cause) {
      if (cause?.name === "TimeoutError") {
        const hint = method === "GET" ? undefined : "A change may still have been saved";
        throw new EasyDBError(`EasyDB did not answer within ${this.#timeout} ms`, { code: "CLIENT_TIMEOUT", hint, cause });
      }
      throw new EasyDBError(`Cannot reach EasyDB at ${this.#url}`, { code: "CONNECTION_FAILED", hint: "Is it running, and is this the API address that 'easydb status' shows?", cause });
    }
    let json;
    try {
      json = JSON.parse(text);
    } catch (cause) {
      throw new EasyDBError(`The server at ${this.#url} did not answer like EasyDB (HTTP ${res.status})`, { code: "BAD_RESPONSE", status: res.status, cause });
    }
    if (!res.ok) throw new EasyDBError(json.error?.message ?? `HTTP ${res.status}`, { ...json.error, status: res.status });
    return json;
  }

  collection(name) {
    return new Collection((m, p, b) => this.#request(m, `/collections/${part(name, "The collection name")}${p}`, b), name);
  }

  async collections() {
    return (await this.#request("GET", "/collections")).collections;
  }

  createCollection(name, { fields = [], strict = false } = {}) {
    const list = fields.map((f) => (f.default === undefined ? f : { ...f, default: encode(f.default, f.name) }));
    return this.#request("POST", "/collections", { name, fields: list, strict });
  }

  async dropCollection(name) {
    await this.#request("DELETE", `/collections/${part(name, "The collection name")}`);
  }

  /** Runs an EasyQuery sentence. Put user input in `params`, never in the text. */
  query(text, params) {
    return this.#request("POST", "/query", { query: text, ...(params && { params: encode(params) }) });
  }

  /** Runs several changes together: all of them happen, or none do. */
  async batch(build) {
    const operations = [];
    const on = (collection) => ({
      add: (r) => void operations.push({ op: "add", collection, record: record(r) }),
      update: (id, changes) => void operations.push({ op: "update", collection, id, ...split(changes) }),
      delete: (id) => void operations.push({ op: "delete", collection, id }),
    });
    if ((await build({ collection: on })) !== undefined) throw bad("The batch function should not return a value");
    if (operations.length === 0) return [];
    return (await this.#request("POST", "/batch", { operations })).results;
  }

  status() {
    return this.#request("GET", "/status");
  }
}

/** `undefined` in an update means "remove this field". */
function split(changes) {
  if (!isPlain(changes)) throw bad("The changes must be an object");
  const unset = Object.keys(changes).filter((k) => changes[k] === undefined);
  return { set: encode(changes), ...(unset.length > 0 && { unset }) };
}

class Collection {
  #send;

  constructor(send, name) {
    this.#send = send;
    this.name = name;
  }

  add(data) {
    return this.#send("POST", "/records", record(data));
  }

  /** Adds up to 1000 records: all of them, or none. */
  async addMany(list) {
    if (!Array.isArray(list)) throw bad("addMany needs a list of records");
    if (list.length === 0) return [];
    return (await this.#send("POST", "/records", list.map(record))).records;
  }

  find(id) {
    const path = `/records/${part(id, "The record id")}`;
    return {
      /** The record, or null when there is none. */
      get: () =>
        this.#send("GET", path).catch((e) => {
          if (e.code === "RECORD_NOT_FOUND") return null;
          throw e;
        }),
      update: async (changes) => this.#send("PATCH", path, split(changes)),
      delete: async () => void (await this.#send("DELETE", path)),
    };
  }

  #query() {
    return new Query(this.#send, {});
  }
  where(...args) {
    return this.#query().where(...args);
  }
  sort(field, direction) {
    return this.#query().sort(field, direction);
  }
  select(...fields) {
    return this.#query().select(...fields);
  }
  limit(n) {
    return this.#query().limit(n);
  }
  /** The first records, up to the server's maximum (1000 unless changed). */
  get() {
    return this.#query().get();
  }
  /** Every record, however many there are. Use `limit` or `page` for large collections. */
  all() {
    return this.#query().all();
  }
  page(options) {
    return this.#query().page(options);
  }
  count() {
    return this.#query().count();
  }
  first() {
    return this.#query().first();
  }

  info() {
    return this.#send("GET", "");
  }
  /** Adds a field to the schema, or changes it. */
  setField({ name, ...field }) {
    const d = field.default === undefined ? {} : { default: encode(field.default, name) };
    return this.#send("PUT", `/fields/${part(name, "The field name")}`, { ...field, ...d });
  }
  removeField(name) {
    return this.#send("DELETE", `/fields/${part(name, "The field name")}`);
  }
  setStrict(strict) {
    return this.#send("PATCH", "", { strict });
  }
}

/** Each step returns a new query, so a query can be kept and extended safely. */
class Query {
  #send;
  #q;

  constructor(send, q) {
    this.#send = send;
    this.#q = q;
  }

  #with(change) {
    return new Query(this.#send, { ...this.#q, ...change });
  }

  /** `where("age", ">", 18)`, or a nested condition such as `where({ or: [...] })`. */
  where(...args) {
    let next;
    if (args.length === 1 && isPlain(args[0])) next = condition(args[0]);
    else if (args.length === 3) next = condition({ field: args[0], op: args[1], value: args[2] });
    else throw bad('Use where("field", "is", value)');
    return this.#with({ where: [...(this.#q.where ?? []), next] });
  }
  sort(field, direction = "asc") {
    return this.#with({ sort: [...(this.#q.sort ?? []), { field, direction }] });
  }
  select(...fields) {
    return this.#with({ select: fields.flat() });
  }
  limit(limit) {
    return this.#with({ limit });
  }
  offset(offset) {
    return this.#with({ offset });
  }

  /** The matching records, up to `limit` or the server's own maximum (1000 unless changed). */
  async get() {
    return (await this.#send("POST", "/query", this.#q)).records;
  }
  async first() {
    return (await this.limit(1).get())[0] ?? null;
  }
  async count() {
    return (await this.#send("POST", "/count", { where: this.#q.where })).count;
  }

  /** One page, with the `next` value that fetches the page after it. */
  async page({ size = 50, after } = {}) {
    // Without a sort, continuing after an id stays correct while records are added or removed.
    const byId = !this.#q.sort?.length;
    const from = after === undefined || after === null ? {} : byId ? { after } : { offset: Number(after) };
    const r = await this.#send("POST", "/query", { ...this.#q, limit: size, ...from });
    const next = !r.hasMore ? null : byId ? r.records.at(-1).id : (from.offset ?? this.#q.offset ?? 0) + r.records.length;
    return { records: r.records, next };
  }

  async all() {
    if (this.#q.limit !== undefined || this.#q.offset !== undefined) return this.get();
    const out = [];
    for (let after; after !== null; ) {
      const p = await this.page({ size: 1000, after });
      out.push(...p.records);
      after = p.next;
    }
    return out;
  }

  #filter(action) {
    if (!this.#q.where) throw bad(`${action} needs a where`);
    if (this.#q.limit !== undefined || this.#q.offset !== undefined || this.#q.sort) throw bad(`${action} changes every match, so it cannot be used with limit, offset or sort`);
    return { where: this.#q.where };
  }
  /** Updates every match in one step and returns how many changed. */
  async update(changes) {
    return (await this.#send("POST", "/update", { ...this.#filter("update"), ...split(changes) })).count;
  }
  async delete() {
    return (await this.#send("POST", "/delete", this.#filter("delete"))).count;
  }
}

function condition(c) {
  if (Array.isArray(c.and)) return { and: c.and.map(condition) };
  if (Array.isArray(c.or)) return { or: c.or.map(condition) };
  if (isPlain(c.not)) return { not: condition(c.not) };
  if (c.value === undefined) throw bad(`The condition on '${c.field}' has no value. Use null to look for empty fields`);
  return { field: c.field, op: c.op, value: encode(c.value, c.field) };
}

module.exports = { EasyDB, EasyDBError };
