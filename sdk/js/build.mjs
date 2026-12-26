// index.js is the source. This writes the CommonJS copy and its types.
import { readFileSync, writeFileSync } from "node:fs";
const file = (n) => new URL(n, import.meta.url);
const esm = readFileSync(file("index.js"), "utf8");
const out = {
  "index.cjs": '"use strict";\n// Generated from index.js by build.mjs. Do not edit.\n' + esm.replaceAll(/^export class/gm, "class") + "\nmodule.exports = { EasyDB, EasyDBError };\n",
  "index.d.cts": readFileSync(file("index.d.ts"), "utf8"),
};
for (const [name, text] of Object.entries(out)) {
  if (!process.argv.includes("--check")) writeFileSync(file(name), text);
  else if (readFileSync(file(name), "utf8") !== text) throw new Error(`${name} is out of date. Run: npm run build`);
}
