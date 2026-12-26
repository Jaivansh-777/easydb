// Compiled, never run: proves the declarations accept good code and refuse mistakes.
import { EasyDB } from "../index.js";
const db = new EasyDB({ url: "http://localhost:8081", apiKey: "k" });
interface Customer { name: string; age?: number; joined?: Date }
const customers = db.collection<Customer>("customers");
export async function check() {
  const c = await customers.add({ name: "A", joined: new Date() });
  const id: string = c.id;
  const joined: string | undefined = c.joined;
  await customers.where("age", ">", 18).sort("name").get();
  await customers.find(id).update({ age: undefined, "address.city": "Sirsa" });
  // @ts-expect-error name is required
  await customers.add({ age: 1 });
  // @ts-expect-error unknown field
  customers.where("nmae", "is", 1);
  // @ts-expect-error unknown comparison
  customers.where("name", "like", 1);
  return joined;
}
