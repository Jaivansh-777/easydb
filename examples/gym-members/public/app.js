const $ = (s) => document.querySelector(s);
const make = (tag, text) => Object.assign(document.createElement(tag), { textContent: text });
const day = (iso) => new Date(iso).toLocaleDateString(undefined, { day: "numeric", month: "long", year: "numeric", timeZone: "UTC" });

async function call(method, path, data) {
  const res = await fetch(path, { method, ...(data && { headers: { "content-type": "application/json" }, body: JSON.stringify(data) }) });
  const answer = await res.json();
  if (res.status === 401 && path !== "/api/session") show(false);
  if (!res.ok) throw new Error(answer.error);
  return answer;
}
function show(signedIn) {
  $("#door").hidden = signedIn;
  $("#desk").hidden = !signedIn;
}
const attempt = (note, work) => work().catch((e) => { note.textContent = e instanceof TypeError ? "The front desk computer is offline" : e.message; });

let turn = 0;
async function load() {
  const mine = ++turn;
  const params = new URLSearchParams();
  if ($("#search").value.trim()) params.set("search", $("#search").value);
  if ($("#due").ariaPressed === "true") params.set("due", "1");
  const d = await call("GET", `/api/members?${params}`);
  if (mine !== turn) return; // a newer search is on its way
  show(true);
  $("#due").textContent = `Due within 7 days: ${d.due}`;
  if (!$("#join").plan.options.length) for (const [name, p] of Object.entries(d.plans)) $("#join").plan.append(new Option(`${name}, ₹${p.price}`, name));
  $("#list").replaceChildren(...d.members.map((m) => {
    const li = document.createElement("li");
    const late = new Date(m.paidUntil) < new Date();
    li.classList.toggle("late", late);
    const renew = make("button", `Renew ₹${d.plans[m.plan].price}`);
    renew.ariaLabel = `Renew ${m.name} for ₹${d.plans[m.plan].price}`;
    renew.onclick = () => {
      renew.disabled = true;
      void attempt($("#note"), async () => {
        try {
          const r = await call("POST", `/api/renew/${m.id}`, {});
          $("#note").textContent = `${m.name} is paid until ${day(r.paidUntil)}`;
        } finally {
          await load();
        }
      });
    };
    li.append(make("strong", m.name), make("span", `${m.phone}, ${m.plan}, ${late ? "ended" : "paid until"} ${day(m.paidUntil)}`), renew);
    return li;
  }));
  if (!d.members.length) $("#list").append(make("li", d.total ? "Nobody matches" : "No members yet. Add the first one above."));
}

$("#door form").onsubmit = (e) => {
  e.preventDefault();
  void attempt($("#door [role=status]"), async () => { await call("POST", "/api/session", { password: e.target.password.value }); await load(); });
};
$("#search").oninput = () => void attempt($("#note"), load);
$("#due").onclick = () => { $("#due").ariaPressed = String($("#due").ariaPressed !== "true"); void attempt($("#note"), load); };
$("#join").onsubmit = (e) => {
  e.preventDefault();
  void attempt($("#note"), async () => {
    const data = Object.fromEntries(new FormData(e.target));
    await call("POST", "/api/members", data);
    e.target.reset();
    $("details").open = false;
    $("#note").textContent = `${data.name} is a member now`;
    await load();
  });
};
await attempt($("#door [role=status]"), async () => { try { await load(); } catch (e) { show(false); if (e.message !== "Please sign in") throw e; } });
