// A very small web server shared by the examples: JSON routes, one public folder, safe limits.
import { EasyDB, EasyDBError } from "@easydb/client";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, join } from "node:path";

export class Refuse extends Error {
  constructor(status, message) {
    super(message);
    this.status = status;
  }
}

/** Each app gets its own key, which can only do what that app needs. */
export function connect(variable) {
  const apiKey = process.env[variable];
  if (!apiKey) throw new Error(`${variable} is not set. Run "npm run setup" first`);
  return new EasyDB({ url: process.env.EASYDB_URL ?? "http://127.0.0.1:8081", apiKey });
}

/** Checks text from a visitor. The database checks types again. */
export function text(value, name, max = 200) {
  if (typeof value !== "string" || !value.trim()) throw new Refuse(400, `Please fill in ${name}`);
  if (value.length > max) throw new Refuse(400, `${name} is too long`);
  return value.trim();
}

/** Allows `limit` calls per minute from one address. Behind a proxy, limit there instead. */
export function limiter(limit) {
  const seen = new Map();
  setInterval(() => seen.clear(), 60_000).unref();
  return (req) => {
    const ip = req.socket.remoteAddress;
    seen.set(ip, (seen.get(ip) ?? 0) + 1);
    if (seen.get(ip) > limit) throw new Refuse(429, "Too many tries. Please wait a minute");
  };
}

const types = { ".html": "text/html; charset=utf-8", ".js": "text/javascript; charset=utf-8", ".css": "text/css; charset=utf-8" };

async function body(req) {
  // Browsers cannot send this type to another site without permission, which blocks forged forms.
  if (!req.headers["content-type"]?.startsWith("application/json")) throw new Refuse(415, "Send JSON");
  let size = 0;
  const parts = [];
  for await (const part of req) {
    size += part.length;
    if (size > 20_000) throw new Refuse(413, "That is too much text");
    parts.push(part);
  }
  try {
    const data = JSON.parse(Buffer.concat(parts).toString());
    if (data && typeof data === "object") return data;
  } catch {}
  throw new Refuse(400, "The request is not valid JSON");
}

/** `routes` maps "GET /api/x" to an async function. A route ending in "/:id" receives the id. */
export function serve(folder, routes, port) {
  const server = createServer(async (req, res) => {
    const send = (status, data, headers = {}) => res.writeHead(status, { "content-type": "application/json", ...headers }).end(JSON.stringify(data));
    try {
      const url = new URL(req.url, "http://x");
      const cut = url.pathname.lastIndexOf("/");
      const exact = routes[`${req.method} ${url.pathname}`];
      const route = exact ?? routes[`${req.method} ${url.pathname.slice(0, cut)}/:id`];
      if (route) {
        const headers = {};
        const data = await route({ req, url, headers, id: exact ? undefined : decodeURIComponent(url.pathname.slice(cut + 1)), data: req.method === "GET" ? {} : await body(req) });
        return send(200, data ?? {}, headers);
      }
      const name = url.pathname === "/" ? "index.html" : url.pathname.slice(1);
      if (req.method !== "GET" || !/^[\w-]+\.(html|js|css)$/.test(name)) throw new Refuse(404, "Not found");
      const file = await readFile(join(folder, "public", name)).catch(() => { throw new Refuse(404, "Not found"); });
      res.writeHead(200, { "content-type": types[extname(name)], "content-security-policy": "default-src 'self'; frame-ancestors 'none'", "x-content-type-options": "nosniff" }).end(file);
    } catch (e) {
      if (e instanceof Refuse) return send(e.status, { error: e.message });
      // Mistakes in the visitor's data are safe to explain. Everything else stays in the log.
      if (e instanceof EasyDBError && e.code === "VALIDATION_ERROR") return send(400, { error: e.message });
      console.error(e);
      send(500, { error: "Something went wrong. Please try again later" });
    }
  });
  // Only this machine can connect. On a server, put a web server with HTTPS in front.
  return new Promise((done) => server.listen(port, "127.0.0.1", () => {
    console.log(`Open http://127.0.0.1:${server.address().port}`);
    done(server);
  }));
}
