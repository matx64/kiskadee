import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { test } from "node:test";
import { setTimeout as sleep } from "node:timers/promises";

const KEY = "k".repeat(32);
const here = import.meta.dirname;

function start(directory) {
  const server = spawn(process.execPath, [path.join(here, "../npm/server.js"), directory], {
    env: { ...process.env, PORT: "0", HOST: "127.0.0.1" },
  });
  let output = "";
  server.stdout.on("data", (chunk) => (output += chunk));
  server.stderr.on("data", (chunk) => (output += chunk));
  return { server, output: () => output };
}

async function address({ server, output }) {
  for (let attempt = 0; attempt < 200; attempt++) {
    const port = output().match(/running on port (\d+)/)?.[1];
    if (port) return `http://127.0.0.1:${port}`;
    if (server.exitCode !== null) break;
    await sleep(50);
  }
  throw new Error(`the server didn't start:\n${output()}`);
}

async function stop({ server }, signal) {
  if (server.exitCode !== null || server.signalCode !== null) return;
  server.kill(signal);
  await once(server, "exit");
}

test("the server runs checks by itself and a restart keeps its state", async (t) => {
  const directory = await mkdtemp(path.join(here, ".project-"));
  const started = [];
  const open = () => {
    started.push(start(directory));
    return started.at(-1);
  };
  t.after(async () => {
    await Promise.all(started.map((each) => stop(each, "SIGKILL")));
    await rm(directory, { recursive: true, force: true });
  });
  await writeFile(path.join(directory, ".env"), `KISKADEE_KEY=${KEY}\nWEBHOOK_URL=http://127.0.0.1:9/\n`);
  await writeFile(path.join(directory, "kiskadee.toml"), '[webhook]\n[[job]]\nid = "backup"\nevery = "1h"\n');

  const status = async (base) => {
    const response = await fetch(`${base}/api/status`, { headers: { authorization: `Bearer ${KEY}` } });
    return response.json();
  };
  const first = open();
  let base = await address(first);
  while (!(await status(base)).last_run_at) await sleep(50);
  assert.equal((await fetch((await status(base)).monitors[0].ping_url)).status, 200);
  const { last_ok_at: reported } = (await status(base)).monitors[0];
  assert.ok(reported);

  const second = open();
  await once(second.server, "exit");
  assert.equal(second.server.exitCode, 1);
  assert.match(second.output(), /already running/);

  await stop(first, "SIGKILL");
  base = await address(open());
  const after = await status(base);
  assert.equal(after.monitors[0].last_ok_at, reported);

  const signIn = await fetch(`${base}/login`, {
    method: "POST",
    redirect: "manual",
    headers: { "x-forwarded-proto": "https" },
    body: new URLSearchParams({ key: KEY }),
  });
  assert.match(signIn.headers.get("set-cookie"), /^__Host-kiskadee=.*; Secure/);
});
