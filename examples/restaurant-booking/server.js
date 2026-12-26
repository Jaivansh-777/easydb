// A restaurant menu with table booking. Two people can never get the same table at the same time,
// because every booking holds a unique slot and the database refuses the second one.
import { connect, limiter, Refuse, serve, text } from "../web.js";

const db = connect("RESTAURANT_KEY");
const slow = limiter(10);
const tables = [2, 2, 4, 4, 6, 8]; // seats
const hours = ["18:00", "19:30", "21:00"];

function when(day, hour) {
  const time = `${day} ${hour}`;
  const at = new Date(`${day}T${hour}:00`);
  if (!/^\d{4}-\d{2}-\d{2}$/.test(day ?? "") || Number.isNaN(at.getTime()) || !hours.includes(hour)) throw new Refuse(400, "Please choose a day and a time");
  if (at < new Date() || at > new Date(Date.now() + 90 * 86_400_000)) throw new Refuse(400, "Bookings are open for the next 90 days");
  return time;
}

await serve(import.meta.dirname, {
  "GET /api/menu": async () => ({ dishes: await db.collection("dishes").select("name", "section", "price").all(), hours }),
  "POST /api/bookings": async ({ req, data }) => {
    slow(req);
    const time = when(data.day, data.hour);
    const guests = Number(data.guests);
    if (!Number.isInteger(guests) || guests < 1 || guests > 8) throw new Refuse(400, "We can seat 1 to 8 guests");
    const person = { name: text(data.name, "your name"), phone: text(data.phone, "your phone number", 20) };
    const taken = new Set((await db.collection("bookings").where("time", "is", time).get()).map((b) => b.table));
    for (const [i, seats] of tables.entries()) {
      const table = i + 1;
      if (seats < guests || taken.has(table)) continue;
      try {
        await db.collection("bookings").add({ slot: `${time} table ${table}`, time, table, guests, ...person });
        return { table, time };
      } catch (e) {
        // Someone took this table a moment ago. Try the next one.
        if (e.code !== "UNIQUE_VIOLATION") throw e;
      }
    }
    throw new Refuse(409, "That time is full. Please try another one");
  },
}, process.env.PORT ?? 3002);
