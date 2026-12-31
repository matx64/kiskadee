import { readFileSync, readdirSync } from "node:fs";
import { registerHooks } from "node:module";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";

const here = import.meta.dirname;
const MAX_BODY = 64 * 1024;
const TYPES = {
  ".css": "text/css; charset=utf-8",
  ".html": "text/html; charset=utf-8",
  ".ico": "image/x-icon",
  ".js": "text/javascript; charset=utf-8",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".txt": "text/plain; charset=utf-8",
  ".webmanifest": "application/manifest+json",
  ".woff2": "font/woff2",
};
const WORKERS = `
export class WorkerEntrypoint {
  constructor(ctx, env) {
    this.ctx = ctx;
    this.env = env;
  }
}
export const tracing = { getActiveSpan() {} };
`;

class Statement {
  constructor(database, sql, values = []) {
    this.database = database;
    this.sql = sql;
    this.values = values;
  }

  bind(...values) {
    return new Statement(this.database, this.sql, values);
  }

  execute() {
    return this.database.prepare(this.sql).all(...this.values);
  }

  async all() {
    return { success: true, results: this.execute(), meta: {} };
  }

  async run() {
    return this.all();
  }

  async first(column) {
    const row = this.execute()[0];
    if (!row) return null;
    return column ? row[column] : row;
  }
}

class D1Database {
  constructor(database) {
    this.database = database;
  }

  prepare(sql) {
    return new Statement(this.database, sql);
  }

  async batch(statements) {
    return transaction(this.database, () =>
      statements.map((statement) => ({ success: true, results: statement.execute(), meta: {} })),
    );
  }
}

function transaction(database, work) {
  database.exec("BEGIN IMMEDIATE");
  try {
    const result = work();
    database.exec("COMMIT");
    return result;
  } catch (error) {
    if (database.isTransaction) database.exec("ROLLBACK");
    throw error;
  }
}

function openDatabase(file) {
  const database = new DatabaseSync(file);
  database.exec("PRAGMA locking_mode = EXCLUSIVE; PRAGMA journal_mode = WAL; PRAGMA synchronous = FULL");
  database.exec(
    `CREATE TABLE IF NOT EXISTS d1_migrations (
       id INTEGER PRIMARY KEY AUTOINCREMENT,
       name TEXT UNIQUE,
       applied_at TIMESTAMP DEFAULT CURRENT_TIMESTAMP NOT NULL
     )`,
  );
  const applied = new Set(database.prepare("SELECT name FROM d1_migrations").all().map(({ name }) => name));
  const folder = path.join(here, "migrations");
  for (const name of readdirSync(folder).sort()) {
    if (applied.has(name)) continue;
    transaction(database, () => {
      database.exec(readFileSync(path.join(folder, name), "utf8"));
      database.prepare("INSERT INTO d1_migrations (name) VALUES (?)").run(name);
    });
  }
  database.exec("UPDATE runs SET lease_until = 0");
  return database;
}

function readAssets() {
  const folder = path.join(here, "assets");
  const assets = new Map();
  for (const entry of readdirSync(folder, { recursive: true, withFileTypes: true })) {
    const type = TYPES[path.extname(entry.name)];
    if (!entry.isFile() || !type) continue;
    const file = path.join(entry.parentPath, entry.name);
    const url = `/${path.relative(folder, file).split(path.sep).join("/")}`;
    const cache = url.startsWith("/fonts/") ? "public, max-age=31536000, immutable" : "no-cache";
    const headers = { "content-type": type, "cache-control": cache, "x-content-type-options": "nosniff" };
    assets.set(url.replace(/\.html$/, ""), { headers, body: readFileSync(file) });
  }
  return assets;
}

function patchFetch() {
  const send = globalThis.fetch;
  globalThis.fetch = async (input, init) => {
    const request = new Request(input, init);
    request.headers.set("connection", "close");
    try {
      return await send(request);
    } catch (error) {
      const { message, code } = error.cause ?? {};
      throw message || code || error;
    }
  };
}

let monitor;
async function loadMonitor() {
  if (monitor) return monitor;
  registerHooks({
    resolve: (specifier, context, next) =>
      specifier === "cloudflare:workers"
        ? { url: `data:text/javascript,${encodeURIComponent(WORKERS)}`, shortCircuit: true }
        : next(specifier, context),
  });
  globalThis.addEventListener ??= () => {};
  patchFetch();
  monitor = (await import("./build/index.js")).default;
  return monitor;
}

async function readBody(request) {
  const chunks = [];
  let length = 0;
  for await (const chunk of request) {
    if (length < MAX_BODY) chunks.push(chunk);
    length += chunk.length;
  }
  return Buffer.concat(chunks).subarray(0, MAX_BODY);
}

async function toRequest(incoming) {
  const { method, headers, url } = incoming;
  const forwarded = headers["x-forwarded-proto"]?.split(",")[0].trim();
  const origin = `${forwarded === "https" ? "https" : "http"}://${headers.host ?? "localhost"}`;
  const body = await readBody(incoming);
  return new Request(new URL(origin + url), {
    method,
    headers: Object.entries(headers).map(([name, value]) => [name, String(value)]),
    body: ["GET", "HEAD"].includes(method) ? undefined : body,
  });
}

export async function open({ config, env, file }) {
  const Monitor = await loadMonitor();
  globalThis.__kiskadee_config = config;
  Monitor.prototype.check(config);
  const database = openDatabase(file);
  const assets = readAssets();
  const bindings = {
    ...Object.fromEntries(Object.entries(env).filter(([, value]) => value)),
    OWN_SERVER: "true",
    DB: new D1Database(database),
  };
  const create = () => new Monitor({ waitUntil() {}, passThroughOnException() {} }, bindings);

  async function answer(incoming, outgoing) {
    const reading = ["GET", "HEAD"].includes(incoming.method);
    const asset = reading && assets.get(incoming.url.split("?")[0]);
    if (asset) {
      outgoing.writeHead(200, { ...asset.headers, "content-length": asset.body.length });
      outgoing.end(incoming.method === "HEAD" ? undefined : asset.body);
      return;
    }
    let request;
    try {
      request = await toRequest(incoming);
    } catch {
      outgoing.writeHead(400).end("Bad request");
      return;
    }
    const response = await create().fetch(request);
    const body = Buffer.from(await response.arrayBuffer());
    outgoing.writeHead(response.status, [...response.headers].flat());
    outgoing.end(incoming.method === "HEAD" ? undefined : body);
  }

  return {
    handle: (incoming, outgoing) =>
      answer(incoming, outgoing).catch((error) => {
        console.error("request failed:", error);
        if (!outgoing.headersSent) outgoing.writeHead(500);
        outgoing.end();
      }),
    check: (scheduledTime) => create().scheduled({ scheduledTime, cron: "* * * * *" }),
    close: () => database.close(),
  };
}
