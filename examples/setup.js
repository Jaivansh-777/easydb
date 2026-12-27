// Creates the collections, some sample content and one limited key per example.
// Run it once: EASYDB_ADMIN_KEY=edb_... npm run setup
import { EasyDB } from "@easydb/client";
import { randomBytes } from "node:crypto";
import { existsSync, writeFileSync } from "node:fs";

const url = process.env.EASYDB_URL ?? "http://127.0.0.1:8081";
const apiKey = process.env.EASYDB_ADMIN_KEY;
const target = new URL(process.env.EXAMPLES_ENV ?? ".env", import.meta.url);
if (!apiKey) throw new Error("Set EASYDB_ADMIN_KEY to the admin key that 'easydb init' printed");
if (existsSync(target)) throw new Error("The examples are already set up. Delete examples/.env to make new keys");
const db = new EasyDB({ url, apiKey });

const string = (name, more) => ({ name, type: "string", ...more });
const number = (name, more) => ({ name, type: "number", ...more });
const date = (name, more) => ({ name, type: "date", ...more });
const must = { required: true };

const collections = {
  projects: [string("title", must), string("summary", must), number("year", must)],
  leads: [string("name", must), string("email", must), string("message", must), string("status", { default: "new", indexed: true }), date("received", { default: "now" })],
  dishes: [string("name", must), string("section", must), number("price", must)],
  // One table at one time is one unique text, so the database itself makes double booking impossible.
  bookings: [string("slot", { ...must, unique: true }), string("name", must), string("phone", must), number("guests", must), number("table", must), string("time", { ...must, indexed: true })],
  members: [string("name", must), string("phone", { ...must, unique: true }), string("plan", must), date("paidUntil", { ...must, indexed: true })],
  payments: [string("member", { ...must, indexed: true }), number("amount", must), date("at", { default: "now" })],
};
const existing = new Set((await db.collections()).map((c) => c.name));
for (const [name, fields] of Object.entries(collections)) if (!existing.has(name)) await db.createCollection(name, { fields, strict: true });

if ((await db.collection("projects").count()) === 0) {
  await db.collection("projects").addMany([
    { title: "Hill Road Clinic", summary: "Appointments moved from a paper diary to a page that patients use on their phones.", year: 2026 },
    { title: "Bright Steps School", summary: "Admissions, notices and fee dates in one place for parents.", year: 2025 },
    { title: "Kisan Tools", summary: "A catalogue of 400 parts that shopkeepers can search by photo number.", year: 2025 },
  ]);
}
if ((await db.collection("dishes").count()) === 0) {
  await db.collection("dishes").addMany([
    { section: "To start", name: "Dahi ke kebab", price: 220 },
    { section: "To start", name: "Tandoori mushroom", price: 240 },
    { section: "Mains", name: "Dal makhani", price: 260 },
    { section: "Mains", name: "Kadhai paneer", price: 310 },
    { section: "Mains", name: "Bajra roti", price: 40 },
    { section: "Sweet", name: "Gur ki kheer", price: 150 },
  ]);
}

// Keys are made over the API too. The SDK leaves key management out on purpose.
async function key(name, permissions) {
  const res = await fetch(`${url}/v1/keys`, { method: "POST", headers: { authorization: `Bearer ${apiKey}`, "content-type": "application/json" }, body: JSON.stringify({ name, permissions }) });
  const json = await res.json();
  if (!res.ok) throw new Error(json.error.message);
  return json.secret;
}
const password = randomBytes(9).toString("base64url");
const lines = [
  `EASYDB_URL=${url}`,
  `AGENCY_KEY=${await key("Example: agency site", { projects: ["read"], leads: ["create"] })}`,
  `RESTAURANT_KEY=${await key("Example: restaurant booking", { dishes: ["read"], bookings: ["read", "create"] })}`,
  `GYM_KEY=${await key("Example: gym members", { members: ["read", "create", "update"], payments: ["read", "create"] })}`,
  `GYM_PASSWORD=${password}`,
];
writeFileSync(target, lines.join("\n") + "\n", { mode: 0o600, flag: "wx" });
console.log("Ready. The keys and the gym password are in examples/.env");
