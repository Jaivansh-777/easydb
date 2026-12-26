// Starts EasyDB and all three examples, then uses them like a visitor would.
import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { after, before, test } from "node:test";
import { EasyDB, EasyDBError } from "@easydb/client";

const here = import.meta.dirname;
const bin = resolve(process.env.EASYDB_BIN ?? join(here, "../target/debug/easydb"));
const dir = mkdtempSync(join(tmpdir(), "easydb-examples-"));
const cli = (...args) => execFileSync(bin, args, { cwd: dir, encoding: "utf8" });
const apps = {};
const children = [];
let env, admin;

before(async () => {
  const key = cli("init").match(/edb_\w+/)[0];
  const config = join(dir, "easydb.json");
  writeFileSync(config, JSON.stringify({ ...JSON.parse(readFileSync(config, "utf8")), apiPort: 0, dashboardPort: 0 }));
  cli("start", "--background");
  const url = JSON.parse(readFileSync(join(dir, "easydb-data/server.json"), "utf8")).api;
  admin = new EasyDB({ url, apiKey: key });
  const file = join(dir, "env");
  execFileSync(process.execPath, ["setup.js"], { cwd: here, env: { ...process.env, EASYDB_URL: url, EASYDB_ADMIN_KEY: key, EXAMPLES_ENV: `file://${file}` } });
  env = Object.fromEntries(readFileSync(file, "utf8").trim().split("\n").map((l) => l.split(/=(.*)/s).slice(0, 2)));
  await Promise.all(["agency-site", "restaurant-booking", "gym-members"].map((name) => new Promise((ready, fail) => {
    const c = spawn(process.execPath, [`${name}/server.js`], { cwd: here, env: { ...process.env, ...env, PORT: "0" }, stdio: ["ignore", "pipe", "inherit"] });
    children.push(c);
    c.once("exit", () => fail(new Error(`${name} stopped`)));
    c.stdout.once("data", (d) => { apps[name] = String(d).match(/http:\S+/)[0]; ready(); });
  })));
});
after(() => {
  children.forEach((c) => c.kill());
  if (existsSync(join(dir, "easydb-data/server.json"))) cli("stop");
  rmSync(dir, { recursive: true });
});

const post = async (url, data, headers = {}) => {
  const r = await fetch(url, { method: "POST", headers: { "content-type": "application/json", ...headers }, body: JSON.stringify(data) });
  return { status: r.status, headers: r.headers, ...(await r.json()) };
};

test("agency site saves leads that its own key cannot read", async () => {
  const site = apps["agency-site"];
  assert.match(await (await fetch(site)).text(), /Northlight/);
  assert.equal((await (await fetch(`${site}/api/projects`)).json()).projects.length, 3);
  const lead = { name: "Asha", email: "asha@example.com", message: "<script>alert(1)</script>" };
  assert.equal((await post(`${site}/api/contact`, lead)).status, 200);
  assert.equal((await post(`${site}/api/contact`, { ...lead, email: "nope" })).status, 400);
  assert.equal((await post(`${site}/api/contact`, { ...lead, message: "" })).error, "Please fill in your message");
  assert.equal((await post(`${site}/api/contact`, { ...lead, status: "won" })).status, 200);
  const saved = await admin.collection("leads").all();
  assert.deepEqual(saved.map((l) => l.status), ["new", "new"], "visitors cannot set internal fields");
  const own = new EasyDB({ url: env.EASYDB_URL, apiKey: env.AGENCY_KEY });
  await assert.rejects(own.collection("leads").all(), (e) => e instanceof EasyDBError && e.code === "FORBIDDEN");
  await post(`${site}/api/contact`, lead);
  assert.equal((await post(`${site}/api/contact`, lead)).status, 429);
  for (const path of ["/server.js", "/..%2fserver.js", "/../.env"]) assert.equal((await fetch(site + path)).status, 404);
});

test("restaurant never books one table twice", async () => {
  const site = apps["restaurant-booking"];
  const day = new Date(Date.now() + 3 * 86_400_000).toISOString().slice(0, 10);
  const ask = (guests, more) => post(`${site}/api/bookings`, { day, hour: "19:30", guests, name: "R", phone: "98", ...more });
  // Tables for 5 or more: numbers 5 and 6. Six people ask at the same moment.
  const answers = await Promise.all(Array.from({ length: 6 }, () => ask(5)));
  assert.deepEqual(answers.filter((a) => a.status === 200).map((a) => a.table).sort(), [5, 6]);
  assert.equal(answers.filter((a) => a.status === 409).length, 4);
  assert.equal((await ask(9)).status, 400);
  assert.equal((await ask(2, { day: "2020-01-01" })).status, 400);
  assert.equal(await admin.collection("bookings").count(), 2);
});

test("gym renewals are saved once and together with their payment", async () => {
  const site = apps["gym-members"];
  assert.equal((await fetch(`${site}/api/members`)).status, 401);
  assert.equal((await post(`${site}/api/members`, { name: "x", phone: "1", plan: "Monthly" })).status, 401);
  assert.equal((await post(`${site}/api/session`, { password: "wrong" })).status, 401);
  const login = await post(`${site}/api/session`, { password: env.GYM_PASSWORD });
  const cookie = { cookie: login.headers.get("set-cookie").split(";")[0] };
  const list = async (q = "") => (await fetch(`${site}/api/members${q}`, { headers: cookie })).json();
  assert.equal((await post(`${site}/api/members`, { name: "Vikas", phone: "98120", plan: "Monthly" }, cookie)).status, 200);
  assert.equal((await post(`${site}/api/members`, { name: "Copy", phone: "98120", plan: "Monthly" }, cookie)).status, 409);
  assert.equal(await admin.collection("payments").count(), 1, "a refused member must not leave a payment");
  const [m] = (await list("?search=vik")).members;
  assert.equal((await list("?due=1")).members.length, 0);
  await admin.collection("members").find(m.id).update({ paidUntil: new Date("2026-01-31") });
  assert.equal((await list("?due=1")).due, 1);
  const clicks = await Promise.all([1, 2, 3, 4].map(() => post(`${site}/api/renew/${m.id}`, {}, cookie)));
  const done = clicks.filter((c) => c.status === 200).length;
  const [after] = (await list()).members;
  assert.equal(await admin.collection("payments").count(), 1 + done, "every payment belongs to one renewal");
  assert.ok(done >= 1 && new Date(after.paidUntil) > new Date());
});
