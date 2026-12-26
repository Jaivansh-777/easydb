const list = document.querySelector("#projects");
const make = (tag, text) => Object.assign(document.createElement(tag), { textContent: text });
try {
  const res = await fetch("/api/projects");
  if (!res.ok) throw new Error();
  const { projects } = await res.json();
  for (const p of projects) {
    const li = document.createElement("li");
    li.append(make("span", p.year), make("h3", p.title), make("p", p.summary));
    list.append(li);
  }
} catch {
  list.append(make("p", "Our projects could not be loaded. Please refresh the page."));
}

const form = document.querySelector("form");
form.addEventListener("submit", async (e) => {
  e.preventDefault();
  const [button, status] = [form.querySelector("button"), form.querySelector("[role=status]")];
  button.disabled = true;
  status.textContent = "Sending";
  try {
    const res = await fetch("/api/contact", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(Object.fromEntries(new FormData(form))) });
    if (!res.ok) throw new Error((await res.json()).error);
    form.reset();
    status.textContent = "Thank you. We will write back within two days.";
  } catch (err) {
    status.textContent = err instanceof TypeError ? "You seem to be offline. Your message is still here." : err.message;
  }
  button.disabled = false;
});
