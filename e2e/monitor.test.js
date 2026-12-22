import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { cp, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import http from "node:http";
import net from "node:net";
import path from "node:path";
import { after, before, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { promisify } from "node:util";

const KEY = "k".repeat(32);
const here = import.meta.dirname;
const wrangler = path.join(here, "node_modules/.bin/wrangler");
const env = { ...process.env, CI: "1", WRANGLER_SEND_METRICS: "false" };

const site = { status: 200, headers: {}, body: "all good", delay: 0 };
const outside = { telegramDown: false, telegram: [], email: [] };
let server, worker, directory, base;

before(async () => {
  server = http.createServer(async (request, response) => {
    const body = Buffer.concat(await request.toArray()).toString();
    if (request.url === "/site") {
      await sleep(site.delay);
      response.writeHead(site.status, site.headers).end(site.body);
      return;
    }
    response.setHeader("content-type", "application/json");
    if (request.url === "/telegram/botTELEGRAM/sendMessage") {
      if (outside.telegramDown) {
        const error = { ok: false, error_code: 502, description: "Bad Gateway" };
        response.writeHead(502).end(JSON.stringify(error));
        return;
      }
      const message = JSON.parse(body);
      if (message.text.length > 4096) {
        const error = { ok: false, error_code: 400, description: "message is too long" };
        response.writeHead(400).end(JSON.stringify(error));
        return;
      }
      outside.telegram.push(message);
      const chat = { id: 42, type: "private" };
      response.end(JSON.stringify({ ok: true, result: { message_id: 1, date: 1, chat } }));
    } else if (request.url === "/emails" && request.headers.authorization === "Bearer RESEND") {
      outside.email.push(JSON.parse(body));
      response.end(JSON.stringify({ id: "email" }));
    } else {
      response.writeHead(404).end("{}");
    }
  });
  await once(server.listen(0, "127.0.0.1"), "listening");
  const mock = `http://127.0.0.1:${server.address().port}`;

  directory = await mkdtemp(path.join(here, ".project-"));
  const example = path.join(here, "../example");
  await cp(path.join(example, "worker.js"), path.join(directory, "worker.js"));
  const settings = await readFile(path.join(example, "wrangler.toml"), "utf8");
  await writeFile(
    path.join(directory, "wrangler.toml"),
    settings.replace("node_modules/", "../node_modules/") +
      `\n[vars]\nTELEGRAM_API_URL = "${mock}/telegram"\nRESEND_API_URL = "${mock}"\n`,
  );
  await writeFile(
    path.join(directory, ".dev.vars"),
    `KISKADEE_KEY=${KEY}\nTELEGRAM_BOT_TOKEN=TELEGRAM\nRESEND_API_KEY=RESEND\n`,
  );
  await writeFile(
    path.join(directory, "kiskadee.toml"),
    `
remind_every = "6h"
[telegram]
chat_id = 42
[email]
from = "alerts@example.com"
to = ["me@example.com"]
[[site]]
id = "web"
name = "Website"
url = "${mock}/site"
contains = "good"
[[job]]
id = "backup"
name = "Backup"
every = "1h"
[[job]]
id = "other"
every = "30d"
`,
  );

  const options = { cwd: directory, env };
  await promisify(execFile)(wrangler, ["d1", "migrations", "apply", "DB", "--local"], options);
  const port = await freePort();
  base = `http://127.0.0.1:${port}`;
  worker = spawn(wrangler, ["dev", "--ip", "127.0.0.1", "--port", String(port)], {
    ...options,
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let output = "";
  worker.stdout.on("data", (chunk) => (output += chunk));
  worker.stderr.on("data", (chunk) => (output += chunk));
  for (let attempt = 0; attempt < 300; attempt++) {
    if (await fetch(`${base}/health`).catch(() => null)) return;
    if (worker.exitCode !== null) break;
    await sleep(100);
  }
  throw new Error(`wrangler dev didn't start:\n${output}`);
});

after(async () => {
  if (worker?.exitCode === null) {
    process.kill(-worker.pid, "SIGTERM");
    await once(worker, "exit");
  }
  server?.close();
  if (directory) await rm(directory, { recursive: true, force: true });
});

async function freePort() {
  const probe = net.createServer();
  await once(probe.listen(0, "127.0.0.1"), "listening");
  const { port } = probe.address();
  probe.close();
  return port;
}

const start = Math.floor(Date.now() / 60_000) * 60;

async function run(minute) {
  const time = (start + minute * 60) * 1000;
  const response = await fetch(`${base}/cdn-cgi/handler/scheduled?time=${time}`);
  assert.equal(response.status, 200);
}

async function code(route, options) {
  const response = await fetch(new URL(route, base), options);
  await response.text();
  return response.status;
}

function received() {
  const telegram = outside.telegram.splice(0).map((message) => message.text.split("\n")[0]);
  const email = outside.email.splice(0).map((message) => message.subject);
  return { telegram, email };
}

const nothing = { telegram: [], email: [] };
const both = (text) => ({ telegram: [text], email: [text] });

test("a monitor reports each outage once on every channel", async () => {
  assert.equal(await code("/health"), 503);
  await run(0);
  assert.equal(await code("/health"), 200);
  assert.deepEqual(received(), nothing);

  Object.assign(site, { status: 302, headers: { location: `/login?${"x".repeat(5000)}` } });
  await run(1);
  assert.deepEqual(received(), nothing);
  outside.telegramDown = true;
  await run(2);
  assert.deepEqual(received(), { telegram: [], email: ["🔴 Website is down"] });
  Object.assign(site, { status: 200, headers: {} });
  await run(3);
  const recovered = "🟢 Website is back up after 2m";
  assert.deepEqual(received(), { telegram: [], email: [recovered] });
  outside.telegramDown = false;
  await run(4);
  assert.deepEqual(received(), nothing);
  await run(5);
  assert.deepEqual(received(), { telegram: ["🔴 Website is down", recovered], email: [] });

  site.body = "an error page";
  await run(6);
  await run(7);
  assert.deepEqual(received(), both("🔴 Website is down"));
  site.body = "all good";
  await run(8);
  assert.deepEqual(received(), both(recovered));

  const bearer = (key) => ({ headers: { authorization: `Bearer ${key}` } });
  assert.equal(await code("/api/status"), 401);
  assert.equal(await code("/api/status", bearer("x".repeat(32))), 401);
  assert.equal(await code("/api/test", { method: "POST" }), 401);
  const status = await (await fetch(`${base}/api/status`, bearer(KEY))).json();
  const [backup, other] = status.jobs.map((job) => job.ping_url);

  assert.equal(await code(other.replace("/other/", "/backup/")), 404);
  assert.equal(await code(`${backup}/fail`, { method: "POST", body: "disk full" }), 200);
  await run(9);
  assert.match(outside.telegram[0].text, /reported a failure: disk full/);
  assert.deepEqual(received(), both("🔴 Backup is down"));
  assert.equal(await code(backup), 200);
  await run(10);
  assert.deepEqual(received(), both("🟢 Backup is back up after 1m"));

  site.delay = 500;
  await Promise.all([run(90), run(90)]);
  assert.deepEqual(received(), both("🔴 Backup is down"));
});
