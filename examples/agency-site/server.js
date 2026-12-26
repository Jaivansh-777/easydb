// An agency website: projects come from EasyDB, and the contact form saves leads.
// Its key can read projects and add leads. It cannot read leads, so a hole here leaks none.
import { connect, limiter, Refuse, serve, text } from "../web.js";

const db = connect("AGENCY_KEY");
const slow = limiter(5);

await serve(import.meta.dirname, {
  "GET /api/projects": async () => ({ projects: await db.collection("projects").sort("year", "desc").select("title", "summary", "year").get() }),
  "POST /api/contact": async ({ req, data }) => {
    slow(req);
    const lead = { name: text(data.name, "your name"), email: text(data.email, "your email"), message: text(data.message, "your message", 3000) };
    if (!/^\S+@\S+\.\S+$/.test(lead.email)) throw new Refuse(400, "That email address does not look right");
    await db.collection("leads").add(lead);
  },
}, process.env.PORT ?? 3001);
