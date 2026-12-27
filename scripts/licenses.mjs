// Writes the licences of everything that is built into the program: node scripts/licenses.mjs > file
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";

const root = join(import.meta.dirname, "..");
const texts = (dir) =>
  readdirSync(dir)
    .filter((f) => /^(licen[cs]e|copying|copyright|notice|unlicense)/i.test(f) && !/\.(rs|js|html)$/.test(f))
    .sort()
    .map((f) => [f, join(dir, f)])
    .flatMap(([f, path]) => {
      try {
        return [[f, readFileSync(path, "utf8").trim()]];
      } catch {
        return []; // a folder of licence texts; the crate also has a file
      }
    });

const parts = [];
const cargo = ["metadata", "--format-version", "1", "--locked", "--filter-platform", execFileSync("rustc", ["--print", "host-tuple"]).toString().trim()];
const meta = JSON.parse(execFileSync("cargo", cargo, { cwd: root, maxBuffer: 1 << 28 }));
const packages = new Map(meta.packages.map((p) => [p.id, p]));
const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
const seen = new Set();
const visit = (id) => {
  if (seen.has(id)) return;
  seen.add(id);
  for (const d of nodes.get(id).deps) if (d.dep_kinds.some((k) => k.kind !== "dev")) visit(d.pkg);
};
visit(meta.packages.find((p) => p.name === "easydb").id);
for (const id of seen) {
  const p = packages.get(id);
  if (p.source) parts.push({ name: `${p.name} ${p.version}`, license: p.license, repository: p.repository, texts: texts(dirname(p.manifest_path)) });
}
// The parts of these packages that Next.js copies into the exported pages.
for (const name of ["next", "react", "react-dom", "scheduler", "geist", "lucide-react", "@swc/helpers"]) {
  const dir = join(root, "dashboard/node_modules", name);
  if (!existsSync(dir)) throw new Error(`${name} is missing. Run: npm --prefix dashboard ci`);
  const p = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
  parts.push({ name: `${name} ${p.version} (npm)`, license: p.license, repository: p.repository?.url ?? p.repository, texts: texts(dir) });
}

parts.sort((a, b) => a.name.localeCompare(b.name));
console.log("EasyDB contains the following software. Each part keeps its own licence.\n");
for (const p of parts) {
  if (!p.license) throw new Error(`${p.name} has no licence`);
  console.log(`${"=".repeat(78)}\n${p.name}\nLicence: ${p.license}\nSource: ${p.repository ?? "not given"}\n`);
  if (p.texts.length === 0) console.log("The package contains no licence file.\n");
  for (const [file, text] of p.texts) console.log(`--- ${file}\n\n${text}\n`);
}
