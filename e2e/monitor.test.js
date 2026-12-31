import assert from "node:assert/strict";
import { execFile, spawn } from "node:child_process";
import { once } from "node:events";
import { cp, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import http from "node:http";
import net from "node:net";
import path from "node:path";
import { after, before, describe, test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";
import { promisify } from "node:util";
import { open as openServer } from "../npm/node.js";

const KEY = "k".repeat(32);
const here = import.meta.dirname;
const wrangler = path.join(here, "node_modules/.bin/wrangler");
const env = { ...process.env, CI: "1", WRANGLER_SEND_METRICS: "false" };

const site = { status: 200, headers: {}, body: "all good", delay: 0 };
const unstable = { status: 200 };
const outside = { telegramDown: false, telegram: [], email: [], hooks: {} };
let server, mock, directory, base;

before(async () => {
  server = http.createServer(async (request, response) => {
    const body = Buffer.concat(await request.toArray()).toString();
    if (request.url === "/site") {
      await sleep(site.delay);
      response.writeHead(site.status, site.headers).end(site.body);
      return;
    }
    if (request.url === "/unstable") {
      const known = request.headers.authorization === "Bearer SITE";
      response.writeHead(known ? unstable.status : 401).end();
      return;
    }
    response.setHeader("content-type", "application/json");
    if (request.url === "/registries") {
      const services = [[["com"], []], [["test"], [`http://${request.headers.host}/rdap/`]]];
      response.end(JSON.stringify({ version: "1.0", services }));
    } else if (request.url === "/rdap/domain/example.test") {
      const events = [
        { eventAction: "registration", eventDate: "2020-01-01T00:00:00Z" },
        { eventAction: "expiration", eventDate: new Date((start + 20 * 86400) * 1000).toISOString() },
      ];
      response.end(JSON.stringify({ objectClassName: "domain", ldhName: "EXAMPLE.TEST", events }));
    } else if (request.url === "/telegram/botTELEGRAM/sendMessage") {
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
    } else if (request.url.startsWith("/hooks/")) {
      if (outside.hooksDown) {
        response.writeHead(404).end(`Cannot POST ${request.url}`);
        return;
      }
      outside.hooks[request.url.slice(7)] = JSON.parse(body);
      response.writeHead(204).end();
    } else {
      response.writeHead(404).end("{}");
    }
  });
  await once(server.listen(0, "127.0.0.1"), "listening");
  mock = `http://127.0.0.1:${server.address().port}`;
});

after(() => server.close());

async function listen(handler) {
  const listener = http.createServer(handler);
  await once(listener.listen(0, "127.0.0.1"), "listening");
  return { listener, address: `http://127.0.0.1:${listener.address().port}` };
}

async function startWorker() {
  const example = path.join(here, "../example");
  await cp(path.join(example, "worker.js"), path.join(directory, "worker.js"));
  const settings = await readFile(path.join(example, "wrangler.toml"), "utf8");
  const vars = Object.entries(environment().vars).map(([name, value]) => `${name} = "${value}"\n`);
  await writeFile(
    path.join(directory, "wrangler.toml"),
    `${settings.replaceAll("node_modules/", "../node_modules/")}\n[vars]\n${vars.join("")}`,
  );
  const secrets = Object.entries(environment().secrets).map(([name, value]) => `${name}=${value}\n`);
  await writeFile(path.join(directory, ".dev.vars"), secrets.join(""));
  await writeFile(path.join(directory, "kiskadee.toml"), configuration());

  const options = { cwd: directory, env };
  await promisify(execFile)(wrangler, ["d1", "migrations", "apply", "DB", "--local"], options);
  const port = await freePort();
  base = `http://127.0.0.1:${port}`;
  const worker = spawn(wrangler, ["dev", "--ip", "127.0.0.1", "--port", String(port)], {
    ...options,
    detached: true,
    stdio: ["ignore", "pipe", "pipe"],
  });
  const stop = async () => {
    if (worker.exitCode !== null) return;
    process.kill(-worker.pid, "SIGTERM");
    await once(worker, "exit");
  };
  let output = "";
  worker.stdout.on("data", (chunk) => (output += chunk));
  worker.stderr.on("data", (chunk) => (output += chunk));
  for (let attempt = 0; attempt < 300; attempt++) {
    if (await fetch(`${base}/health`).catch(() => null)) return stop;
    if (worker.exitCode !== null) break;
    await sleep(100);
  }
  await stop();
  throw new Error(`wrangler dev didn't start:\n${output}`);
}

async function startServer() {
  const { vars, secrets } = environment();
  const kiskadee = await openServer({
    config: configuration(),
    env: { ...vars, ...secrets },
    file: path.join(directory, "kiskadee.db"),
  });
  const { listener, address } = await listen(async (request, response) => {
    const url = new URL(request.url, "http://localhost");
    if (url.pathname !== "/cdn-cgi/handler/scheduled") return kiskadee.handle(request, response);
    await kiskadee.check(Number(url.searchParams.get("time")));
    response.end();
  });
  base = address;
  return () => {
    listener.close();
    listener.closeAllConnections();
    kiskadee.close();
  };
}

function environment() {
  return {
    vars: {
      TELEGRAM_API_URL: `${mock}/telegram`,
      RESEND_API_URL: mock,
      RDAP_REGISTRIES_URL: `${mock}/registries`,
    },
    secrets: {
      KISKADEE_KEY: KEY,
      SITE_TOKEN: "SITE",
      TELEGRAM_BOT_TOKEN: "TELEGRAM",
      RESEND_API_KEY: "RESEND",
      DISCORD_WEBHOOK_URL: `${mock}/hooks/discord`,
      SLACK_WEBHOOK_URL: `${mock}/hooks/slack`,
      WEBHOOK_URL: `${mock}/hooks/any`,
    },
  };
}

const configuration = () => `
remind_every = "6h"
domains = ["example.test"]
[telegram]
chat_id = 42
[email]
from = "alerts@example.com"
to = ["me@example.com"]
[discord]
[slack]
[webhook]
[status_page]
title = "Example"
[[site]]
id = "web"
public = true
name = "Website"
url = "${mock}/site"
contains = "good"
successes = 1
[[site]]
id = "unstable"
name = "Unstable site"
url = "${mock}/unstable"
failures = 1
successes = 2
headers = { Authorization = "Bearer \${SITE_TOKEN}" }
[[job]]
id = "backup"
name = "Backup"
every = "1h"
[[job]]
id = "other"
every = "30d"
[[job]]
id = "slow"
name = "Slow job"
every = "1h"
max_runtime = "2h"
`;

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

for (const [name, open] of [
  ["Cloudflare", startWorker],
  ["own server", startServer],
]) {
  describe(name, () => {
    let stop;
    before(async () => {
      directory = await mkdtemp(path.join(here, ".project-"));
      stop = await open();
    });
    after(async () => {
      await stop?.();
      await rm(directory, { recursive: true, force: true });
    });

    test("a monitor reports each outage once on every channel", async () => {
      assert.equal(await code("/health"), 503);
      await run(0);
      assert.equal(await code("/health"), 200);
      assert.deepEqual(received(), nothing);

      Object.assign(site, { status: 302, headers: { location: `/login?${"x".repeat(5000)}` } });
      await run(1);
      assert.deepEqual(received(), both("🟠 example.test expires in 20 days"));
      outside.telegramDown = true;
      await run(2);
      assert.deepEqual(received(), { telegram: [], email: ["🔴 Website is down"] });
      Object.assign(site, { status: 200, headers: {} });
      await run(3);
      const recovered = "🟢 Website is back up after 2 min";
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
      assert.equal(await code("/api/mute?for=1h", { method: "POST" }), 401);
      const status = await (await fetch(`${base}/api/status`, bearer(KEY))).json();
      const [backup, other, slow] = status.monitors.slice(2).map((job) => job.ping_url);

      const post = { method: "POST", ...bearer(KEY) };
      outside.hooksDown = true;
      const tested = await (await fetch(`${base}/api/test`, post)).json();
      for (const channel of ["discord", "slack", "webhook"]) {
        assert.equal(tested[channel], "returned 404", channel);
      }
      outside.hooksDown = false;
      received();
      assert.equal(await code("/api/mute?monitor=slow&for=30d", post), 200);

      assert.equal(await code(other.replace("/other/", "/backup/")), 404);
      assert.equal(await code(`${backup}/fail`, { method: "POST", body: "disk <full> & more" }), 200);
      await run(9);
      assert.match(outside.telegram[0].text, /reported a failure: disk <full> & more/);
      const { "discord?wait=true": discord, slack, any } = outside.hooks;
      assert.match(discord.content, /reported a failure: disk <full> & more/);
      assert.deepEqual(discord.allowed_mentions, { parse: [] });
      assert.match(slack.text, /reported a failure: disk &lt;full&gt; &amp; more/);
      assert.equal(any.title, "🔴 Backup is down");
      assert.match(any.message, /reported a failure: disk <full> & more/);
      assert.deepEqual(received(), both("🔴 Backup is down"));
      assert.equal(await code(backup), 200);
      await run(10);
      assert.deepEqual(received(), both("🟢 Backup is back up after 1 min"));

      site.delay = 500;
      await Promise.all([run(90), run(90)]);
      assert.deepEqual(received(), both("🔴 Backup is down"));

      site.delay = 0;
      assert.equal(await code("/api/mute?monitor=web&for=31d", post), 400);
      assert.equal(await code("/api/mute?id=web&for=1h", post), 400);
      assert.equal(await code("/api/mute?monitor=nope&for=1h", post), 404);
      assert.equal(await code("/api/mute?monitor=web&for=30d", post), 200);
      site.status = 500;
      await run(91);
      await run(92);
      assert.deepEqual(received(), nothing);
      assert.equal(await code("/api/unmute?monitor=web", post), 200);
      await run(93);
      assert.deepEqual(received(), both("🔴 Website is down"));
      site.status = 200;

      assert.equal(await code("/api/mute?for=1h", post), 200);
      assert.equal(await code(`${slow}/start`), 200);
      await run(94);
      const { monitors } = await (await fetch(`${base}/api/status`, bearer(KEY))).json();
      assert.ok(monitors[4].muted_until > monitors[0].muted_until);
      assert.deepEqual(received(), both("🟢 Website is back up after 3 min"));
      assert.equal(await code("/api/unmute", post), 200);
      await run(95);
      assert.deepEqual(received(), both("🔴 Slow job is down"));

      unstable.status = 503;
      await run(96);
      assert.deepEqual(received(), both("🔴 Unstable site is down"));
      unstable.status = 200;
      await run(97);
      assert.deepEqual(received(), nothing);
      await run(98);
      assert.deepEqual(received(), both("🟢 Unstable site is back up after 2 min"));

      assert.equal(await code("/health"), 503);
      await run(0);
      received();
      assert.equal(await code("/health"), 200);
    });

    test("only the public status page opens without signing in", async () => {
      const open = async (route, cookie = "", options = {}) => {
        const response = await fetch(base + route, { redirect: "manual", headers: { cookie }, ...options });
        return { status: response.status, headers: response.headers, body: await response.text() };
      };
      const signIn = (key) => open("/login", "", { method: "POST", body: new URLSearchParams({ key }) });

      const refused = await signIn("x".repeat(32));
      assert.equal(refused.status, 401);
      assert.equal(refused.headers.get("set-cookie"), null);
      const cookie = (await signIn(KEY)).headers.get("set-cookie").split(";")[0];
      const later = cookie.replace(/=(\d+)/, (_, expires) => `=${Number(expires) + 1}`);

      for (const route of ["/", "/incidents", "/alerts", "/monitors/backup"]) {
        assert.equal((await open(route)).status, 303, route);
        assert.equal((await open(route, later)).status, 303, route);
        const page = await open(route, cookie);
        assert.equal(page.status, 200, route);
        assert.match(page.body, /Backup|Telegram/, route);
      }
      for (const route of ["/alerts/test", "/mute", "/unmute"]) {
        assert.equal((await open(route, "", { method: "POST" })).status, 401, route);
      }
      const crossSite = await open("/logout", "", { method: "POST" });
      assert.equal(crossSite.headers.get("set-cookie"), null);

      const page = await open("/status");
      assert.equal(page.status, 200);
      assert.match(page.body, /Website/);
      assert.doesNotMatch(page.body, /Backup|127\.0\.0\.1|\/ping\//);
    });
  });
}
