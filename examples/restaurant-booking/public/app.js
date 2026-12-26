const make = (tag, text) => Object.assign(document.createElement(tag), { textContent: text });
const [menu, form] = [document.querySelector("#menu"), document.querySelector("form")];
const status = form.querySelector("[role=status]");
const iso = (d) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
form.day.min = iso(new Date());
form.day.value = iso(new Date(Date.now() + 86_400_000));

try {
  const res = await fetch("/api/menu");
  if (!res.ok) throw new Error();
  const { dishes, hours } = await res.json();
  for (const [section, list] of Map.groupBy(dishes, (d) => d.section)) {
    const dl = document.createElement("dl");
    for (const d of list) {
      const row = document.createElement("div");
      row.append(make("dt", d.name), make("dd", `₹${d.price}`));
      dl.append(row);
    }
    menu.append(make("h2", section), dl);
  }
  hours.forEach((hour, i) => {
    const label = make("label", hour);
    label.prepend(Object.assign(document.createElement("input"), { type: "radio", name: "hour", value: hour, checked: i === 1 }));
    document.querySelector("#hours").append(label);
  });
} catch {
  menu.append(make("p", "The menu could not be loaded. Please refresh the page."));
}

form.addEventListener("submit", async (e) => {
  e.preventDefault();
  const button = form.querySelector("button");
  button.disabled = true;
  status.textContent = "Looking for a table";
  try {
    const res = await fetch("/api/bookings", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(Object.fromEntries(new FormData(form))) });
    const answer = await res.json();
    if (!res.ok) throw new Error(answer.error);
    status.textContent = `Table ${answer.table} is yours, ${answer.time}. See you then.`;
  } catch (err) {
    status.textContent = err instanceof TypeError ? "You seem to be offline. Please try again." : err.message;
  }
  button.disabled = false;
});
