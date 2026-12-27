// Checks that every relative link in the Markdown files leads to a file and a heading that exist.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, normalize } from "node:path";

process.chdir(join(import.meta.dirname, ".."));
const files = execFileSync("git", ["ls-files", "--cached", "--others", "--exclude-standard", "*.md"], { encoding: "utf8" }).split("\n").filter((f) => f && existsSync(f));
const prose = (f) => readFileSync(f, "utf8").replace(/^```[\s\S]*?^```/gm, "");
const anchors = (f) => [...prose(f).matchAll(/^#+ (.+)$/gm)].map(([, h]) => h.toLowerCase().replace(/[^\p{L}\p{N} _-]/gu, "").replace(/ /g, "-"));
let bad = 0;
for (const file of files) {
  for (const [, link] of prose(file).matchAll(/\]\(([^)\s]+)\)/g)) {
    if (/^[a-z]+:/.test(link)) continue;
    const [path, anchor] = link.split("#");
    const target = path ? normalize(join(dirname(file), path)) : file;
    if (!existsSync(target) || (anchor && !anchors(target).includes(anchor))) {
      console.error(`${file}: ${link} does not exist`);
      bad = 1;
    }
  }
}
process.exitCode = bad;
