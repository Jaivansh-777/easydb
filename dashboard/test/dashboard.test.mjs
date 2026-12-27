// Drives the dashboard in a real browser against the real EasyDB binary.
// SHOTS=<folder> also saves screenshots of every page.
// SLOWDOWN=12 makes the browser 12 times slower, which finds tests that do not wait properly.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { after, before, test } from "node:test";
import { chromium } from "playwright-core";

const bin = resolve(process.env.EASYDB_BIN ?? join(import.meta.dirname, "../../target/release/easydb"));
const shots = process.env.SHOTS && resolve(process.env.SHOTS);
const dir = mkdtempSync(join(tmpdir(), "easydb-ui-"));
const cli = (...args) => execFileSync(bin, args, { cwd: dir, encoding: "utf8" });
let admin, url, browser, page;
const problems = [];

/** Waits long enough for a busy machine. This changes no expectation. */
const prepare = async () => {
  page.setDefaultTimeout(30_000);
  if (!process.env.SLOWDOWN) return;
  const devtools = await page.context().newCDPSession(page);
  await devtools.send("Emulation.setCPUThrottlingRate", { rate: Number(process.env.SLOWDOWN) });
};
const shot = async (name) => shots && (await page.screenshot({ path: join(shots, `${name}.png`) }));
const button = (name) => page.getByRole("button", { name, exact: true });
const see = (text) => page.getByText(text).first().waitFor();
const gone = (locator) => locator.waitFor({ state: "detached" });
const rows = (q) => JSON.parse(cli("query", q, "--json")).records;

before(async () => {
  if (shots) mkdirSync(shots, { recursive: true });
  admin = cli("init").match(/edb_\w+/)[0];
  const file = join(dir, "easydb.json");
  writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), apiPort: 0, dashboardPort: 0 }));
  cli("start", "--background");
  url = JSON.parse(readFileSync(join(dir, "easydb-data/server.json"), "utf8")).dashboard;
  browser = await chromium.launch();
  page = await browser.newPage({ viewport: { width: 1280, height: 800 }, colorScheme: "light" });
  await prepare();
  page.on("pageerror", (e) => problems.push(e.message));
  page.on("console", (m) => m.type() === "error" && !/status of 4\d\d/.test(m.text()) && problems.push(m.text()));
});
after(async () => {
  await browser?.close();
  cli("stop");
  rmSync(dir, { recursive: true });
});

test("signing in", async () => {
  await page.goto(url);
  await page.getByLabel("Admin key").fill("edb_wrong_key");
  await button("Sign in").click();
  await see("This API key is not valid");
  await shot("sign-in");
  await page.getByLabel("Admin key").fill(admin);
  await button("Sign in").click();
  await see("Create your first table");
  await page.reload();
  await see("Create your first table");
});

test("schema, then records", async () => {
  await page.getByRole("link", { name: "Tables", exact: true }).click();
  await button("New table").click();
  await page.getByLabel("Table name").fill("1 bad name");
  await button("Create table").click();
  await see("Start the table name with an English letter");
  await page.getByLabel("Table name").fill("customers");
  await button("Remove column 1").click();
  await button("Create table").click();
  await see("This table has no columns yet");

  await page.getByRole("tab", { name: "columns" }).click();
  for (const [name, type, rule] of [["name", "string", "Must be filled"], ["age", "number", "Fast search"], ["active", "boolean"], ["joined", "date"]]) {
    await button("Add column").click();
    await page.getByLabel("Name").fill(name);
    await page.getByLabel("Type").selectOption(type);
    if (rule) await page.getByRole("checkbox", { name: rule }).check();
    await button("Save column").click();
    await gone(page.getByRole("dialog"));
  }
  await page.getByRole("row").nth(4).waitFor();
  assert.equal(await page.getByRole("row").count(), 5);

  await page.getByRole("tab", { name: "rows" }).click();
  await button("Add row").click();
  await see("Type something in this row first");
  // The form for one row also takes columns that the table does not have.
  const typed = page.getByLabel("New name");
  await typed.fill("Rahul");
  await page.getByLabel("New age").fill("31");
  await page.getByLabel("New joined").fill("2026-01-10");
  await page.getByLabel("New active").selectOption("true");
  await page.getByLabel("New age").press("Enter");
  await see("Row added");
  await page.waitForFunction(() => document.activeElement?.getAttribute("aria-label") === "New name");
  assert.equal(await typed.inputValue(), "");
  await page.getByLabel("New age").fill("5");
  await page.keyboard.press("Enter");
  await see("'name' is required");
  await page.getByLabel("New age").fill("");
  await page.getByRole("button", { name: /^Open row/ }).click();
  const form = page.getByRole("dialog");
  await button("Add another column").click();
  await form.getByLabel("Column name").fill("notes");
  await form.getByLabel("notes", { exact: true }).fill("regular");
  await button("Save changes").click();
  await gone(form);
  const [r] = rows("show customers");
  assert.deepEqual([r.name, r.age, r.active, r.joined, r.notes], ["Rahul", 31, true, "2026-01-10T00:00:00.000Z", "regular"]);
});

test("editing, searching, sorting and filtering", async () => {
  cli("query", 'add customer with name "Asha Verma", age 24, active false, seen date "2026-02-01", address {city: "Hisar"}');
  cli("query", 'add customer with name "Meena Devi", age 47, tags ["vip", "gym"]');
  await button("Refresh").click();
  await see("Meena Devi");

  const cell = page.getByRole("cell", { name: /^age: 24/ });
  await cell.click();
  await page.getByLabel("age", { exact: true }).fill("old");
  await page.keyboard.press("Enter");
  await see('"old" is not a number');
  await page.getByLabel("age", { exact: true }).fill("25");
  await page.keyboard.press("Enter");
  await page.getByRole("cell", { name: /^age: 25/ }).waitFor();
  // A date outside the schema stays a date after an edit.
  await page.getByRole("cell", { name: /^seen: 2026-02-01/ }).press("Enter");
  await page.getByLabel("seen", { exact: true }).fill("2026-02-02");
  await page.keyboard.press("Enter");
  await page.getByRole("cell", { name: /^seen: 2026-02-02/ }).waitFor();
  assert.equal(rows('show customers where age is 25 and seen is date "2026-02-02"').length, 1);
  await shot("table");

  const names = async () => (await page.getByRole("cell", { name: /^name: / }).allInnerTexts()).map((t) => t.trim());
  await page.getByRole("button", { name: /^age Number/ }).click();
  await page.waitForFunction(() => document.querySelector('th[aria-sort="ascending"]'));
  await page.waitForFunction(() => document.querySelector("tbody td:nth-child(2)")?.textContent === "Asha Verma");
  assert.deepEqual(await names(), ["Asha Verma", "Rahul", "Meena Devi"]);

  await page.getByLabel("Search text").fill("meena");
  await see("1 to 1 of 1");
  assert.deepEqual(await names(), ["Meena Devi"]);
  await page.getByLabel("Search text").fill("");
  await see("1 to 3 of 3");
  await button("Filter").click();
  await page.getByLabel("Column", { exact: true }).selectOption("age");
  await page.getByLabel("Comparison").selectOption(">");
  await page.getByLabel("Value").fill("30");
  await button("Apply").click();
  await see("1 to 2 of 2");
  await see("Used a range of the index on age");
  await button("Remove filter on age").click();
  await see("1 to 3 of 3");

  await page.getByRole("button", { name: /^Open row/ }).first().click();
  await shot("record");
  await page.getByRole("dialog").getByLabel("address", { exact: true }).fill('{"city": "Sirsa"}');
  await button("Save changes").click();
  await gone(page.getByRole("dialog"));
  assert.equal(rows('show customers where address.city is "Sirsa"').length, 1);
  await page.getByRole("button", { name: /^Delete row/ }).first().click();
  await button("Delete row").click();
  await gone(page.getByRole("dialog"));
  assert.equal(rows("show customers").length, 2);
});

test("pages of records", async () => {
  cli("query", 'add item with n 0');
  execFileSync(bin, ["shell"], { cwd: dir, input: Array.from({ length: 119 }, (_, i) => `add item with n ${i + 1}`).join("\n") });
  await page.goto(`${url}/table?c=items`);
  await see("1 to 50 of 120");
  await button("Next page").click();
  // The page must not jump back a moment after the table was opened.
  await page.waitForTimeout(500);
  await see("51 to 100 of 120");
  await button("Next page").click();
  await see("101 to 120 of 120");
  assert.ok(await button("Next page").isDisabled());
  // Deleting everything on the last page shows the page before it.
  cli("query", "delete all items where n >= 100");
  await button("Refresh").click();
  await see("51 to 100 of 100");
});

test("playground", async () => {
  await page.getByRole("link", { name: "Playground" }).click();
  const box = page.getByLabel("Query");
  await box.fill("show customers where age is old");
  await page.keyboard.press("Enter");
  await see("Expected a value but found 'old'");
  assert.equal(await page.locator("pre .decoration-wavy").innerText(), "old");
  await shot("playground-error");
  await box.fill("show customers sorted by age");
  await page.keyboard.press("Enter");
  await see("2 records");
  await shot("playground");
  await button("Show JSON").click();
  await see('"name": "Rahul"');
});

test("stored HTML is shown as text", async () => {
  const evil = '<img src=x onerror="window.hacked=1"><script>window.hacked=1</script>';
  cli("query", `add visitor with name '${evil}'`);
  await page.goto(`${url}/table?c=visitors`);
  await see("<img src=x");
  await page.goto(`${url}/playground`);
  await page.getByLabel("Query").fill("show visitors");
  await page.keyboard.press("Enter");
  await see("<img src=x");
  assert.equal(await page.locator('img[src="x"]').count(), 0);
  assert.equal(await page.evaluate(() => window.hacked), undefined);
  // Even markup that reached the page could not run a script.
  const policy = (await page.request.get(url)).headers()["content-security-policy"];
  assert.match(policy, /script-src 'self'( 'sha256-[^']+')+;/);
  cli("query", "delete all visitors");
});

test("keys", async () => {
  await page.getByRole("link", { name: "Keys and access" }).click();
  await button("Create key").click();
  const form = page.getByRole("dialog");
  await form.getByLabel("Name").fill("contact form");
  await form.getByRole("button", { name: "Create key" }).click();
  await see("Tick at least one box");
  await form.getByLabel("create customers").check();
  await shot("key");
  await form.getByRole("button", { name: "Create key" }).click();
  const secret = await page.locator("dialog code").innerText();
  assert.match(secret, /^edb_/);
  await button("I saved it").click();
  await shot("keys");
  await button("Edit access").click();
  await page.getByLabel("read customers").check();
  await button("Save access").click();
  await see("read, create");
  await button("Revoke").last().click();
  await button("Revoke key").click();
  await gone(page.getByRole("cell", { name: /contact form/ }));
});

test("backups", async () => {
  await page.getByRole("link", { name: "Backups" }).click();
  await button("Back up now").click();
  await see(/^backup-/);
  await shot("backups");
  const [file] = await Promise.all([page.waitForEvent("download"), button("Download").click()]);
  const saved = join(dir, "downloaded.easydb");
  await file.saveAs(saved);
  cli("query", "delete all customers");
  await page.getByLabel("Backup file").setInputFiles(saved);
  await see(/^uploaded-/);
  await button("Restore").first().click();
  assert.ok(await button("Replace all data").isDisabled());
  await page.getByLabel("Type restore to confirm").fill("restore");
  await button("Replace all data").click();
  await see(/^before-restore-/);
  assert.equal(rows("show customers").length, 2);
});

test("activity, settings, documentation and overview", async () => {
  await page.getByRole("link", { name: "Activity" }).click();
  await button("Check all data").click();
  await see(/^No problems in/);
  await see("Revoked API key");
  await shot("activity");
  await page.getByRole("link", { name: "Settings" }).click();
  await page.getByLabel(/^Websites that may/).fill("*");
  await button("Save settings").click();
  await see("is not a website origin");
  await page.getByLabel(/^Websites that may/).fill("https://example.com");
  await button("Save settings").click();
  await see("Settings saved");
  assert.match(readFileSync(join(dir, "easydb.json"), "utf8"), /https:\/\/example\.com/);
  await shot("settings");
  await page.getByRole("link", { name: "Documentation" }).click();
  await see("Asking in plain words");
  await shot("docs");
  await page.getByRole("link", { name: "Overview" }).click();
  await see("Data on disk");
  await shot("overview");
});

test("a ready-made table, a new column and a link that signs in", async () => {
  const link = cli("open", "--no-browser").match(/http\S+#code=\w+/)[0];
  const other = await browser.newContext({ viewport: { width: 1280, height: 800 } });
  const main = page;
  page = await other.newPage();
  await prepare();
  await page.goto(link);
  await see("Data on disk");
  assert.equal(new URL(page.url()).hash, "", "the code must not stay in the address");
  await button("New table").click();
  await button("Orders").click();
  await shot("new-table");
  await page.getByLabel("Table name").fill("Shop orders");
  await button("Create table").click();
  await page.getByRole("heading", { name: "Shop_orders" }).waitFor();
  for (const [who, amount] of [["Asha", "250"], ["Vikas", "90"]]) {
    await page.getByLabel("New customer").fill(who);
    await page.getByLabel("New item").fill("Thali");
    await page.getByLabel("New amount").fill(amount);
    await page.keyboard.press("Enter");
    await page.getByRole("cell", { name: `customer: ${who}` }).waitFor();
  }
  await button("Add column").click();
  await page.getByLabel("Name").fill("Table number");
  await page.getByLabel("Type").selectOption("number");
  await button("Save column").click();
  await page.getByLabel("New Table_number").waitFor();
  await shot("new-row");
  const saved = rows("show Shop_orders");
  assert.deepEqual(saved.map((r) => [r.customer, r.amount]), [["Asha", 250], ["Vikas", 90]]);
  await other.close();
  // The link works once.
  const late = await browser.newContext();
  page = await late.newPage();
  await page.goto(link);
  await page.getByLabel("Admin key").waitFor();
  await late.close();
  page = main;
});

test("dark theme and small screens", async () => {
  await button("Use dark theme").click();
  await page.reload();
  await see("Data on disk");
  assert.equal(await page.evaluate(() => getComputedStyle(document.body).backgroundColor), "rgb(12, 12, 12)");
  await shot("overview-dark");
  await page.goto(`${url}/table?c=customers`);
  await see("Rahul");
  await shot("table-dark");
  await page.setViewportSize({ width: 390, height: 844 });
  for (const path of ["", "/table?c=customers", "/playground", "/keys", "/backups", "/activity", "/settings", "/docs"]) {
    await page.goto(url + path);
    await page.locator("h1").waitFor();
    await page.waitForLoadState("networkidle");
    const wide = await page.evaluate(() => document.documentElement.scrollWidth);
    assert.ok(wide <= 390, `${path || "/"} is ${wide}px wide on a phone`);
  }
  await page.goto(`${url}/table?c=customers`);
  await see("Rahul");
  await shot("table-phone");
});

test("deleting a table and signing out", async () => {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.getByRole("tab", { name: "columns" }).click();
  await shot("schema-dark");
  await button("Delete table").click();
  await page.getByLabel("Type customers to confirm").fill("customers");
  await page.getByRole("dialog").getByRole("button", { name: "Delete table" }).click();
  await page.getByRole("heading", { name: "Tables" }).waitFor();
  await gone(page.getByRole("link", { name: /^customers/ }));
  await button("Sign out").click();
  await page.getByLabel("Admin key").waitFor();
  assert.deepEqual(problems, [], "the browser reported problems");
});
