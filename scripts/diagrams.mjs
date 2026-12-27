// Draws the architecture diagrams: node scripts/diagrams.mjs
// With --check it only reports whether the saved files are up to date.
// The drawings are plain SVG in the style of a blueprint and need no other program.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const folder = join(import.meta.dirname, "../docs/architecture/diagrams");
const esc = (s) => String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");

const STYLE = `
  .bg { fill: #123f7a } .grid { fill: none; stroke: #ffffff; stroke-opacity: 0.07 }
  .group { fill: #0f376c; stroke: #ffffff; stroke-opacity: 0.55 } .inner { fill: #0c2e5c; stroke: #ffffff; stroke-opacity: 0.55 }
  .box { fill: #174b8f; stroke: #ffffff } .strong { fill: #ffffff; stroke: #ffffff } .soft { fill: #123f7a; stroke: #ffffff; stroke-dasharray: 4 3 }
  .line { fill: none; stroke: #ffffff } .head { fill: #ffffff } .rule { stroke: #ffffff; stroke-opacity: 0.55 }
  text { font-family: -apple-system, "Segoe UI", Helvetica, Arial, sans-serif; font-size: 12px; fill: #ffffff }
  .t { font-weight: 600; font-size: 13px } .g { font-weight: 600 } .n { font-size: 11.5px }
  .m { font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; font-size: 11.5px }
  .strong-t { fill: #0c2e5c } .halo { stroke: #123f7a; stroke-width: 5px; paint-order: stroke; stroke-linejoin: round }`;

class Drawing {
  parts = [];
  constructor(name, height, title, description) {
    Object.assign(this, { name, height, title, description });
  }
  text(x, y, s, cls = "", anchor = "start") {
    this.parts.push(`<text x="${x}" y="${y}" class="${cls}" text-anchor="${anchor}">${esc(s)}</text>`);
  }
  rect(x, y, w, h, cls, r = 3) {
    this.parts.push(`<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" class="${cls}"/>`);
  }
  /** A labelled boundary such as a process or a crate. */
  group(x, y, w, h, label, cls = "group") {
    this.rect(x, y, w, h, cls, 4);
    this.text(x + 12, y + 19, label, "g");
  }
  /** A component: a title, then lines of detail. Lines that start with ` are file names or bytes. */
  box(x, y, w, h, title, lines = [], cls = "box") {
    this.rect(x, y, w, h, cls);
    const top = y + (h - (16 + lines.length * 16)) / 2 + 13;
    const extra = cls === "strong" ? " strong-t" : "";
    this.text(x + 12, top, title, "t" + extra);
    lines.forEach((l, i) => this.text(x + 12, top + 16 * (i + 1), l.replace(/^`/, ""), (l.startsWith("`") ? "m" : "") + extra));
  }
  /** An arrow through the given points. The label sits at `at`, or in the middle of the first part. */
  arrow(points, label, { at, anchor = "start", dashed, both } = {}) {
    const d = points.map((p, i) => `${i ? "L" : "M"}${p[0]} ${p[1]}`).join(" ");
    const start = both ? ' marker-start="url(#back)"' : "";
    this.parts.push(`<path d="${d}" class="line" marker-end="url(#head)"${start}${dashed ? ' stroke-dasharray="4 3"' : ""}/>`);
    if (!label) return;
    const [[x1, y1], [x2, y2]] = points;
    const [x, y] = at ?? [(x1 + x2) / 2 + (x1 === x2 ? 8 : 0), (y1 + y2) / 2 + (x1 === x2 ? 4 : -6)];
    this.text(x, y, label, "n halo", at || x1 === x2 ? anchor : "middle");
  }
  rule(x1, y1, x2, y2) {
    this.parts.push(`<path d="M${x1} ${y1} L${x2} ${y2}" class="rule"/>`);
  }
  /** A row of fields, drawn with widths that are not to scale. */
  bytes(x, y, h, fields) {
    for (const [w, name, size] of fields) {
      this.rect(x, y, w, h, "box", 0);
      this.text(x + w / 2, y + (size ? h / 2 - 2 : h / 2 + 4), name, "m", "middle");
      if (size) this.text(x + w / 2, y + h / 2 + 13, size, "n", "middle");
      x += w;
    }
  }
  svg() {
    return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 880 ${this.height}" width="880" height="${this.height}" role="img" aria-labelledby="title desc">
<title id="title">${esc(this.title)}</title>
<desc id="desc">${esc(this.description)}</desc>
<style>${STYLE}
</style>
<defs>
<marker id="head" viewBox="0 0 8 8" refX="7.5" refY="4" markerWidth="8" markerHeight="8" orient="auto"><path d="M0 0.5 L8 4 L0 7.5 Z" class="head"/></marker>
<marker id="back" viewBox="0 0 8 8" refX="7.5" refY="4" markerWidth="8" markerHeight="8" orient="auto-start-reverse"><path d="M0 0.5 L8 4 L0 7.5 Z" class="head"/></marker>
<pattern id="paper" width="20" height="20" patternUnits="userSpaceOnUse"><path d="M20 0 L0 0 L0 20" class="grid"/></pattern>
</defs>
<rect width="880" height="${this.height}" class="bg"/>
<rect width="880" height="${this.height}" fill="url(#paper)"/>
${this.parts.join("\n")}
</svg>
`;
  }
}

const drawings = [];
const draw = (name, height, title, description, fill) => {
  const d = new Drawing(name, height, title, description);
  fill(d);
  drawings.push(d);
};

draw("system", 836, "System architecture", "Clients call two HTTP routers inside one easydb process. Both share handlers and access control, which use two instances of the storage engine, each with its own files.", (d) => {
  d.group(20, 16, 840, 104, "Clients");
  d.box(40, 46, 220, 58, "Command line", ["`crates/cli"]);
  d.box(330, 46, 220, 58, "Your server with the SDK", ["`sdk/js"]);
  d.box(620, 46, 220, 58, "Browser with the dashboard", ["`dashboard/"]);
  d.group(20, 176, 840, 520, "One process: easydb");
  d.box(40, 208, 510, 58, "API router, port 8081", ["Accepts API keys and the local token"]);
  d.box(620, 208, 220, 58, "Dashboard router, port 8080", ["Session cookie, static files"]);
  d.arrow([[200, 104], [200, 208]], "HTTP, local token");
  d.arrow([[440, 104], [440, 208]], "HTTP, API key");
  d.arrow([[730, 104], [730, 208]], "HTTP, cookie");
  d.box(40, 318, 510, 58, "Request handlers", ["Authorise each statement, then run it on a blocking thread"]);
  d.box(620, 318, 220, 58, "Access control", ["Keys, rights, sessions, limits"]);
  d.arrow([[295, 266], [295, 318]]);
  d.arrow([[650, 266], [650, 292], [480, 292], [480, 318]]);
  d.arrow([[550, 347], [620, 347]], "check");
  d.group(40, 420, 510, 260, "Engine, main database", "inner");
  d.box(56, 450, 478, 44, "Database API", ["One transaction for each statement or batch"]);
  d.arrow([[295, 376], [295, 450]], "Statement", { at: [303, 407] });
  d.box(56, 526, 148, 58, "Query front end", ["Text or JSON"]);
  d.box(221, 526, 148, 58, "Execution", ["Access path, schema"]);
  d.box(386, 526, 148, 58, "Transactions", ["One writer, readers"]);
  d.arrow([[130, 494], [130, 526]]);
  d.arrow([[295, 494], [295, 526]]);
  d.arrow([[460, 494], [460, 526]]);
  d.box(221, 612, 148, 58, "Index subsystem", ["B+ trees"]);
  d.box(386, 612, 148, 58, "Pager", ["WAL, cache, recovery"]);
  d.arrow([[295, 584], [295, 612]]);
  d.arrow([[460, 584], [460, 612]]);
  d.arrow([[369, 641], [386, 641]]);
  d.group(620, 420, 220, 260, "Engine, system database", "inner");
  d.box(636, 450, 188, 76, "Second instance", ["Same code, own files", "1 MB page cache"]);
  d.box(636, 546, 188, 60, "Collections", ["`keys", "`events"]);
  d.arrow([[810, 376], [810, 450]]);
  d.group(20, 728, 840, 92, "Data folder");
  d.text(40, 784, "Also: lock, server.json, server.log, backups/", "n");
  d.box(300, 756, 114, 46, "wal.log", ["Newest commits"]);
  d.box(424, 756, 126, 46, "data.edb", ["All pages"]);
  d.box(636, 756, 188, 46, "system/", ["wal.log and data.edb"]);
  d.arrow([[430, 670], [430, 712], [357, 712], [357, 756]]);
  d.arrow([[487, 670], [487, 756]]);
  d.arrow([[730, 680], [730, 756]]);
});

draw("write-path", 806, "Write path", "Nine steps from an HTTP request to the reply. The commit is durable after the log is synced in step six. Failures before that leave no change.", (d) => {
  d.text(40, 28, "Step", "g");
  d.text(560, 28, "If it fails here", "g");
  const steps = [
    ["1  Receive", ["Find the key, check rate and size limits, parse JSON"], ["Error 4xx. Nothing was changed."]],
    ["2  Build and authorise the statement", ["EasyQuery text or structured JSON becomes a Statement"], ["Error 400 or 403. Nothing was changed."]],
    ["3  Take the writer lock", ["One write transaction exists at a time"], ["Error 503 if an earlier disk error", "stopped writes."]],
    ["4  Change private copies of pages", ["Validate schema and unique values, update record", "and index trees. Readers do not see these pages."], ["The transaction is dropped.", "Every change of the request is gone."]],
    ["5  Build one log batch", ["Next transaction number, header page, a CRC-32 for", "each page and one for the batch"], []],
    ["6  Append to wal.log, then fdatasync", ["The request waits here for the disk"], ["All later writes stop. This commit is", "there or not after a restart, never half."]],
    ["7  Publish", ["Wait for running reads, then swap in header and pages"], []],
    ["8  Checkpoint, only if the log is long", ["Copy pages to data.edb, sync, empty the log, sync"], ["This commit stays valid.", "All later writes stop."]],
    ["9  Reply", ["The change is confirmed"], []],
  ];
  let y = 42;
  steps.forEach(([title, lines, fail], i) => {
    const h = 46 + (lines.length - 1) * 16 + 8;
    d.box(40, y, 440, h, title, lines, i === 5 ? "strong" : "box");
    if (fail.length) {
      d.arrow([[480, y + h / 2], [552, y + h / 2]], "", { dashed: true });
      fail.forEach((l, j) => d.text(560, y + h / 2 + 4 + (j - (fail.length - 1) / 2) * 16, l));
    }
    if (i < steps.length - 1) d.arrow([[260, y + h], [260, y + h + 28]]);
    if (i === 5) {
      d.rule(20, y + h + 14, 250, y + h + 14);
      d.rule(270, y + h + 14, 860, y + h + 14);
      d.text(860, y + h + 9, "Durable from here, if the disk honours fdatasync", "g halo", "end");
    }
    y += h + 28;
  });
});

draw("read-path", 872, "Read path", "A query is parsed into a statement, authorised, bound to the schema and given one of three access paths. Every record found is filtered again, then sorted if needed, limited and turned into JSON.", (d) => {
  d.box(40, 20, 250, 58, "EasyQuery text", ["Lexer and recursive descent parser"]);
  d.box(310, 20, 250, 58, "Structured JSON", ["Used by the SDK and the dashboard"]);
  d.box(40, 116, 520, 46, "Statement", ["The same type for both forms. The key needs the right read"]);
  d.arrow([[165, 78], [165, 116]]);
  d.arrow([[435, 78], [435, 116]]);
  d.box(40, 190, 520, 46, "Read transaction", ["A shared lock: one committed state until the end"]);
  d.arrow([[300, 162], [300, 190]]);
  d.box(40, 264, 520, 62, "Bind and choose an access path", ["Match literals to field types, then take the best rule that applies.", "There are no statistics and no cost estimates"]);
  d.arrow([[300, 236], [300, 264]]);
  d.box(40, 376, 160, 92, "By id", ["The filter requires", "one exact id:", "one tree lookup"]);
  d.box(220, 376, 160, 92, "Index", ["Equality or a range:", "scan index entries,", "look up each record"]);
  d.box(400, 376, 160, 92, "Full scan", ["Nothing applies:", "read every record", "in id order"]);
  d.arrow([[120, 326], [120, 376]]);
  d.arrow([[300, 326], [300, 376]]);
  d.arrow([[480, 326], [480, 376]]);
  d.box(40, 518, 520, 62, "Filter every record again", ["The whole condition is evaluated, so an index can only save work,", "not change the answer. The time limit is checked here"]);
  for (const x of [120, 300, 480]) d.arrow([[x, 468], [x, 518]]);
  d.box(40, 630, 250, 78, "Already in order", ["Stop as soon as offset, limit", "and one more record are found"]);
  d.box(310, 630, 250, 78, "Not in order", ["Collect all matches in memory,", "sort, then cut to the limit"]);
  d.arrow([[165, 580], [165, 630]]);
  d.arrow([[435, 580], [435, 630]]);
  d.box(40, 758, 520, 62, "Select fields and serialise", ["JSON with records, hasMore, plan and scanned.", "Dates become ISO 8601 text"]);
  d.arrow([[165, 708], [165, 758]]);
  d.arrow([[435, 708], [435, 758]]);
  d.group(620, 348, 240, 280, "Where a page comes from");
  d.box(636, 380, 208, 52, "1  Logged pages", ["Committed, not yet in data.edb"]);
  d.box(636, 460, 208, 52, "2  Page cache", ["64 MB by default"]);
  d.box(636, 540, 208, 68, "3  data.edb", ["Verify the CRC-32 and the", "page structure, then cache"]);
  d.arrow([[740, 432], [740, 460]], "not found");
  d.arrow([[740, 512], [740, 540]], "not found");
  d.arrow([[560, 406], [636, 406]], "", { both: true });
  d.text(636, 648, "Each tree step asks for one page", "n");
});

draw("storage-files", 742, "File formats", "The byte layout of data.edb, of its pages and cells, and of the write-ahead log.", (d) => {
  d.text(20, 26, "data.edb: pages of 8,192 bytes, addressed by a 32 bit number", "t");
  d.bytes(20, 38, 46, [[120, "page 0", "header"], [140, "page 1", "catalog root"], [120, "page 2", "leaf"], [120, "page 3", "internal"], [120, "page 4", "overflow"], [120, "page 5", "free"], [100, "..."]]);
  d.text(20, 104, "Pages 0 and 1 are fixed. The order of the others is only an example.", "n");

  d.text(20, 142, "Every page starts with 16 bytes", "t");
  d.bytes(20, 154, 46, [[130, "CRC-32", "0, 4 bytes"], [100, "type", "4, 1 byte"], [100, "unused", "5, 1 byte"], [130, "cell count", "6, 2 bytes"], [180, "link", "8, 4 bytes"], [200, "overflow length", "12, 4 bytes"]]);
  d.text(20, 220, "The checksum covers bytes 4 to 8,191. The link is the leftmost child, the next overflow page or the next free page.", "n");

  d.text(20, 258, "Leaf and internal pages", "t");
  d.bytes(20, 270, 46, [[130, "page header", "16 bytes"], [230, "cell offsets", "2 bytes each, in key order"], [300, "cells", "in key order"], [180, "zeros", "unused space"]]);

  d.text(20, 354, "Leaf cell", "t");
  d.bytes(20, 366, 46, [[110, "key length", "2 bytes"], [120, "value length", "4 bytes"], [100, "overflow", "1 byte"], [200, "key", "up to 1,024 bytes"], [310, "value, or first overflow page", "inline up to 1,800 bytes"]]);
  d.text(20, 450, "Internal cell", "t");
  d.bytes(20, 462, 46, [[110, "key length", "2 bytes"], [120, "child page", "4 bytes"], [300, "key", "smallest key allowed in that child"]]);

  d.text(20, 546, "wal.log: a header, then one batch for each commit", "t");
  d.bytes(20, 558, 46, [[150, "magic, log id, CRC", "8 + 8 + 4 bytes"], [150, "batch", "commit n"], [150, "batch", "commit n + 1"], [150, "batch", "commit n + 2"], [240, "nothing, or a torn write"]]);
  d.parts.push(`<path d="M170 604 L20 646 M320 604 L860 646" class="line" stroke-dasharray="4 3"/>`);
  d.bytes(20, 646, 46, [[80, "magic", "4 bytes"], [150, "transaction no.", "8 bytes"], [90, "log id", "8 bytes"], [110, "page count", "4 bytes"], [310, "page number + whole page, repeated", "4 + 8,192 bytes each"], [100, "CRC-32", "4 bytes"]]);
  d.text(20, 716, "The last CRC-32 covers the whole batch. The log id also stands in page 0 of data.edb, so the two files cannot be mixed up.", "n");
});

draw("storage-trees", 560, "Tree organisation", "The catalog tree at page 1 names each collection and points to one record tree and one tree for each index. Index entries hold a record id, which is looked up in the record tree.", (d) => {
  d.group(20, 16, 840, 120, "Catalog tree, root always at page 1");
  d.box(40, 48, 380, 72, "Key: customers", ["Value: record count, strict flag, fields,", "root of the records, root of each index"]);
  d.box(440, 48, 400, 72, "Key: orders", ["One entry for each collection"]);
  d.group(20, 190, 410, 352, "Record tree of customers");
  d.box(120, 224, 210, 46, "Internal page", ["Keys that lead to children"]);
  d.arrow([[225, 120], [225, 224]], "root page", { at: [233, 168] });
  d.box(40, 326, 116, 56, "Leaf", ["id: record", "id: record"]);
  d.box(167, 326, 116, 56, "Leaf", ["id: record", "id: large"]);
  d.box(294, 326, 116, 56, "Leaf", ["id: record", "id: record"]);
  d.arrow([[160, 270], [98, 326]]);
  d.arrow([[225, 270], [225, 326]]);
  d.arrow([[290, 270], [352, 326]]);
  d.box(40, 440, 160, 46, "Overflow page", ["Up to 8,176 bytes"]);
  d.box(244, 440, 160, 46, "Overflow page", ["The rest of the value"]);
  d.arrow([[190, 382], [190, 411], [120, 411], [120, 440]], "value over 1,800 bytes", { at: [198, 415] });
  d.arrow([[200, 463], [244, 463]]);
  d.text(40, 514, "Leaves are not linked. A scan walks down from the root.", "n");
  d.group(450, 190, 410, 352, "Index tree on city");
  d.box(550, 224, 210, 46, "Internal page", ["Keys that lead to children"]);
  d.arrow([[380, 120], [380, 160], [655, 160], [655, 224]], "root page", { at: [663, 184] });
  d.box(470, 326, 175, 72, "Leaf", ['"Hisar" + id', '"Hisar" + id']);
  d.box(665, 326, 175, 72, "Leaf", ['"Rohtak" + id', '"Sirsa" + id']);
  d.arrow([[610, 270], [557, 326]]);
  d.arrow([[700, 270], [752, 326]]);
  d.text(470, 430, "An entry is one key without a value:", "n");
  d.bytes(470, 442, 44, [[60, "type", "1 byte"], [160, "value", "sorts as bytes"], [150, "record id", "text"]]);
  d.text(470, 512, "Order: empty, false, true, numbers, dates, text.", "n");
  d.text(470, 530, "The id then finds the record in the record tree.", "n");
});

draw("recovery", 900, "Startup and crash recovery", "On opening, complete log batches are read, checked and copied into the data file. Several kinds of damage make EasyDB refuse to open.", (d) => {
  d.text(40, 28, "Opening a database", "g");
  d.text(560, 28, "EasyDB refuses to open if", "g");
  const steps = [
    ["1  Lock the folder", ["An operating system lock on the file named lock"], ["another process has the database open"]],
    ["2  Read page 0 of data.edb", ["It may be torn by an interrupted checkpoint,", "so an error is only remembered here"], ["data.edb is missing but wal.log has data"]],
    ["3  Read wal.log and check its header", ["The whole log is read into memory"], ["the header is damaged, or the log is", "missing although data was committed"]],
    ["4  Take complete batches in order", ["Batch checksum, log id and page structure must be right", "and transaction numbers must follow each other"], ["a transaction number is skipped, or a", "page with a right checksum is malformed"]],
    ["5  Search the rest for a good batch", ["An incomplete last batch was never confirmed:", "it is dropped"], ["a good batch follows a bad one, because", "then confirmed data was damaged"]],
    ["6  Compare both files", ["Log id, transaction numbers and file length"], ["the files do not belong together, or", "data.edb was cut short"]],
  ];
  let y = 42;
  for (const [title, lines, stop] of steps) {
    const h = 54 + (lines.length - 1) * 16;
    d.box(40, y, 440, h, title, lines);
    d.arrow([[480, y + h / 2], [552, y + h / 2]], "", { dashed: true });
    stop.forEach((l, j) => d.text(560, y + h / 2 + 4 + (j - (stop.length - 1) / 2) * 16, l));
    d.arrow([[260, y + h], [260, y + h + 28]]);
    y += h + 28;
  }
  d.group(20, y, 840, 210, "7  Checkpoint. The same code runs later, whenever the log is long");
  const at = y + 40;
  d.box(40, at, 180, 62, "Write pages", ["Logged pages go to", "their place in data.edb"]);
  d.box(250, at, 180, 62, "Sync data.edb", ["fdatasync"]);
  d.box(460, at, 180, 62, "Empty the log", ["Cut wal.log to its", "20 byte header"]);
  d.box(670, at, 170, 62, "Sync wal.log", ["fdatasync"]);
  for (const x of [220, 430, 640]) d.arrow([[x, at + 31], [x + 30, at + 31]]);
  d.rule(40, at + 86, 840, at + 86);
  d.text(40, at + 108, "Crash before the log is empty: it still holds every page, whole. The next start writes them again.", "");
  d.text(40, at + 128, "Crash after it: data.edb is complete and synced. If the cut itself is lost, the old batches are applied once more,", "");
  d.text(40, at + 146, "with the same result.", "");
  d.arrow([[260, y + 210], [260, y + 238]]);
  d.box(40, y + 238, 440, 46, "Ready", ["Reads and writes start. The log is empty"], "strong");
  d.height = y + 304;
});

draw("components", 704, "Component dependencies", "Crates and engine modules. Arrows point from the user of an interface to its provider.", (d) => {
  d.text(20, 26, "An arrow points from a component to the one whose interface it uses", "n");
  d.box(20, 44, 180, 58, "examples/", ["Three small apps"]);
  d.box(240, 44, 180, 58, "sdk/js", ["`@easydb/client"]);
  d.box(460, 44, 180, 58, "dashboard/", ["Next.js static export"]);
  d.box(680, 44, 180, 58, "crates/cli", ["`easydb"]);
  d.arrow([[200, 73], [240, 73]]);
  d.group(20, 160, 840, 92, "crates/server");
  d.box(40, 190, 180, 46, "api", ["`HTTP /v1"]);
  d.box(250, 190, 150, 46, "auth", ["`Principal"]);
  d.box(430, 190, 190, 46, "web", ["Embedded dashboard files"]);
  d.box(650, 190, 190, 46, "lib, config", ["`App, Server, Config"]);
  d.arrow([[330, 102], [330, 134], [150, 134], [150, 190]], "HTTP", { at: [240, 129], anchor: "middle" });
  d.arrow([[500, 102], [500, 146], [190, 146], [190, 190]], "HTTP", { at: [420, 141], anchor: "middle" });
  d.arrow([[590, 102], [590, 190]], "copied in at build time", { dashed: true, at: [598, 129] });
  d.arrow([[760, 102], [760, 190]], "library, HTTP", { at: [768, 146] });
  d.arrow([[220, 213], [250, 213]]);
  d.group(20, 300, 840, 388, "crates/engine: no network code, no knowledge of the crates above");
  d.arrow([[440, 252], [440, 332]], "Database, Statement, Outcome, Error", { at: [448, 280] });
  d.box(40, 332, 800, 46, "db", ["`Database, Transaction, Options, Stats"]);
  d.box(40, 416, 240, 58, "query", ["`parse, structured JSON,", "`Statement, Expr"]);
  d.box(320, 416, 240, 58, "exec", ["`get, count, write,", "`set_field"]);
  d.box(600, 416, 190, 58, "check", ["`run, CheckReport"]);
  d.arrow([[160, 378], [160, 416]]);
  d.arrow([[440, 378], [440, 416]]);
  d.arrow([[700, 378], [700, 416]]);
  d.arrow([[320, 445], [280, 445]]);
  d.arrow([[600, 445], [560, 445]]);
  d.box(380, 512, 180, 46, "catalog", ["`Collection, FieldDef"]);
  d.arrow([[470, 474], [470, 512]]);
  d.arrow([[350, 474], [350, 596]]);
  d.arrow([[620, 474], [620, 535], [560, 535]]);
  d.arrow([[660, 474], [660, 577], [530, 577], [530, 596]]);
  d.arrow([[720, 474], [720, 596]]);
  d.box(40, 596, 240, 74, "value, encode, error", ["Shared by all modules:", "types and byte formats"]);
  d.box(320, 596, 240, 74, "btree", ["`get, put, remove, scan,", "`check, validate"]);
  d.arrow([[440, 558], [440, 596]]);
  d.box(600, 596, 240, 74, "pager", ["`Pages, PagesMut, Store,", "`ReadTxn, WriteTxn"]);
  d.arrow([[560, 622], [600, 622]]);
  d.arrow([[600, 648], [560, 648]]);
  d.arrow([[160, 474], [160, 596]]);
  d.arrow([[820, 378], [820, 596]]);
});

draw("runtime", 640, "Runtime and deployment", "All programs run on one machine by default. The easydb server process listens on two loopback ports. Clients on other machines need a reverse proxy that you run.", (d) => {
  d.group(20, 16, 660, 604, "One machine");
  d.box(40, 48, 180, 74, "Browser", ["Dashboard pages and", "session cookie"]);
  d.box(260, 48, 180, 74, "Your server process", ["Holds the API key,", "uses the SDK"]);
  d.box(480, 48, 180, 74, "easydb command", ["One short process for", "each command"]);
  d.group(40, 196, 620, 210, "easydb server process", "inner");
  d.box(60, 228, 180, 58, "Port 8080, dashboard", ["127.0.0.1 by default"]);
  d.box(270, 228, 180, 58, "Port 8081, API", ["127.0.0.1 by default"]);
  d.box(60, 328, 390, 62, "Tokio", ["Network threads for HTTP, a pool of blocking threads for", "database work"]);
  d.arrow([[200, 122], [200, 228]], "HTTP, cookie", { at: [208, 160] });
  d.arrow([[310, 122], [310, 228]], "HTTP, API key", { at: [318, 160] });
  d.arrow([[500, 122], [500, 212], [420, 212], [420, 228]], "HTTP, local token", { at: [508, 160] });
  d.arrow([[150, 286], [150, 328]]);
  d.arrow([[360, 286], [360, 328]]);
  d.box(480, 328, 160, 62, "Two databases", ["Main and system,", "in this process"]);
  d.arrow([[450, 359], [480, 359]]);
  d.group(40, 458, 620, 146, "easydb-data, readable by its owner only", "inner");
  d.box(60, 490, 180, 58, "lock", ["Held while a process has", "the database open"]);
  d.box(260, 490, 180, 58, "data.edb, wal.log", ["And system/ with its own", "pair"]);
  d.box(460, 490, 180, 58, "server.json", ["Addresses and the local", "token, while running"]);
  d.arrow([[560, 390], [560, 432], [350, 432], [350, 490]], "read, write, sync", { at: [440, 427] });
  d.arrow([[640, 122], [640, 180], [670, 180], [670, 519], [640, 519]], "", { dashed: true });
  d.text(60, 582, "Without a running server, the command takes the lock and opens the files itself.", "n");
  d.group(710, 16, 150, 122, "Another machine");
  d.box(722, 48, 126, 74, "Client", ["Must not reach", "EasyDB directly"]);
  d.box(722, 214, 126, 90, "Reverse proxy", ["HTTPS, timeouts,", "connection limits.", "Yours, optional"], "soft");
  d.arrow([[785, 122], [785, 214]], "HTTPS", { dashed: true, at: [793, 170] });
  d.arrow([[722, 259], [450, 259]], "HTTP, API key", { dashed: true, at: [500, 252] });
  d.text(722, 324, "On this machine or", "n");
  d.text(722, 340, "a private network", "n");
});

let stale = false;
for (const d of drawings) {
  const file = join(folder, `${d.name}.svg`);
  if (process.argv.includes("--check")) {
    if (!existsSync(file) || readFileSync(file, "utf8") !== d.svg()) {
      console.error(`${d.name}.svg is not up to date. Run: node scripts/diagrams.mjs`);
      stale = true;
    }
  } else writeFileSync(file, d.svg());
}
process.exitCode = stale ? 1 : 0;
