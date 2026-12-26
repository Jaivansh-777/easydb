// A front-desk tool for a gym: members, who is due, and renewals. Staff sign in with a password.
import { createHash, randomBytes, timingSafeEqual } from "node:crypto";
import { connect, limiter, Refuse, serve, text } from "../web.js";

const db = connect("GYM_KEY");
const members = db.collection("members");
const plans = { Monthly: { months: 1, price: 900 }, Quarterly: { months: 3, price: 2400 }, Yearly: { months: 12, price: 8400 } };
const password = process.env.GYM_PASSWORD;
if (!password) throw new Error('GYM_PASSWORD is not set. Run "npm run setup" first');

const sessions = new Map();
const slow = limiter(10);
const sha = (s) => createHash("sha256").update(s).digest();
const cookie = (req) => /(?:^|; )desk=([\w-]+)/.exec(req.headers.cookie ?? "")?.[1];

/** Wraps a route so only signed-in staff reach it. */
const staff = (route) => async (ctx) => {
  if (!(sessions.get(cookie(ctx.req)) > Date.now())) throw new Refuse(401, "Please sign in");
  return route(ctx);
};

function addMonths(date, n) {
  const d = new Date(date);
  const day = d.getUTCDate();
  d.setUTCDate(1);
  d.setUTCMonth(d.getUTCMonth() + n);
  // 31 January plus one month is the last day of February.
  d.setUTCDate(Math.min(day, new Date(Date.UTC(d.getUTCFullYear(), d.getUTCMonth() + 1, 0)).getUTCDate()));
  return d;
}
const today = () => new Date(new Date().toISOString().slice(0, 10));

await serve(import.meta.dirname, {
  "POST /api/session": async ({ req, data, headers }) => {
    slow(req);
    if (!timingSafeEqual(sha(String(data.password)), sha(password))) throw new Refuse(401, "That password is not right");
    const token = randomBytes(24).toString("base64url");
    for (const [t, end] of sessions) if (end < Date.now()) sessions.delete(t);
    sessions.set(token, Date.now() + 12 * 3_600_000);
    headers["set-cookie"] = `desk=${token}; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200`;
  },
  "GET /api/members": staff(async ({ url }) => {
    const search = url.searchParams.get("search")?.trim();
    const soon = new Date(today().getTime() + 7 * 86_400_000);
    let q = members.sort("paidUntil");
    if (url.searchParams.has("due")) q = q.where("paidUntil", "<=", soon);
    if (search) q = q.where({ or: [{ field: "name", op: "contains", value: search }, { field: "phone", op: "contains", value: search }] });
    const [list, total, due] = await Promise.all([q.limit(200).get(), members.count(), members.where("paidUntil", "<=", soon).count()]);
    return { members: list, total, due, plans };
  }),
  "POST /api/members": staff(async ({ data }) => {
    const plan = plans[data.plan];
    if (!plan) throw new Refuse(400, "Please choose a plan");
    const id = randomBytes(8).toString("hex");
    const paidUntil = addMonths(today(), plan.months);
    try {
      // The member and the first payment are saved together, or not at all.
      await db.batch((b) => {
        b.collection("members").add({ id, name: text(data.name, "the name"), phone: text(data.phone, "the phone number", 20), plan: data.plan, paidUntil });
        b.collection("payments").add({ id: `${id}:first`, member: id, amount: plan.price });
      });
    } catch (e) {
      if (e.code === "UNIQUE_VIOLATION") throw new Refuse(409, "A member with this phone number already exists");
      throw e;
    }
  }),
  "POST /api/renew/:id": staff(async ({ id }) => {
    const member = await members.find(id).get();
    if (!member) throw new Refuse(404, "This member no longer exists");
    const plan = plans[member.plan];
    const from = new Date(Math.max(new Date(member.paidUntil), today()));
    const paidUntil = addMonths(from, plan.months);
    try {
      await db.batch((b) => {
        // The payment id names the end date being extended. A double click tries to extend the
        // same date again, so the second payment is refused and nobody is charged twice.
        b.collection("payments").add({ id: `${id}:after:${member.paidUntil}`, member: id, amount: plan.price });
        b.collection("members").update(id, { paidUntil });
      });
    } catch (e) {
      if (e.code === "UNIQUE_VIOLATION") throw new Refuse(409, "This renewal is already saved");
      throw e;
    }
    return { paidUntil };
  }),
}, process.env.PORT ?? 3003);
