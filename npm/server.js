#!/usr/bin/env -S node --disable-warning=ExperimentalWarning
import { once } from "node:events";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import http from "node:http";
import path from "node:path";

const MINUTE = 60_000;
const folder = path.resolve(process.argv[2] ?? ".");

function stop(message) {
  console.error(message);
  process.exit(1);
}

function readConfig() {
  const file = path.join(folder, "kiskadee.toml");
  if (!existsSync(file)) stop(`There is no kiskadee.toml in ${folder}.`);
  return readFileSync(file, "utf8");
}

async function start() {
  const [major, minor] = process.versions.node.split(".").map(Number);
  if (major < 24 || (major === 24 && minor < 15)) {
    stop(`Kiskadee needs Node.js 24.15 or later. This is ${process.versions.node}.`);
  }
  const secrets = path.join(folder, ".env");
  if (existsSync(secrets)) process.loadEnvFile(secrets);
  if ((process.env.KISKADEE_KEY ?? "").length < 32) {
    stop("Set KISKADEE_KEY in .env to at least 32 characters. To make one, run: openssl rand -hex 32");
  }
  const config = readConfig();
  const data = path.join(folder, "data");
  mkdirSync(data, { recursive: true, mode: 0o700 });
  const { open } = await import("./node.js");
  try {
    return await open({ config, env: process.env, file: path.join(data, "kiskadee.db") });
  } catch (error) {
    if (error.errcode === 5) stop(`Another Kiskadee is already running with ${data}.`);
    return stop(error.message);
  }
}

const kiskadee = await start();
const runs = new Set();
let timer;

function tick() {
  const now = Date.now();
  const run = kiskadee
    .check(now - (now % MINUTE))
    .catch((error) => console.error("run failed:", error))
    .finally(() => runs.delete(run));
  runs.add(run);
  timer = setTimeout(tick, MINUTE - (Date.now() % MINUTE));
}

const server = http.createServer(kiskadee.handle);
server.on("error", (error) => stop(`The server didn't start: ${error.message}`));
server.listen(Number(process.env.PORT || 8787), process.env.HOST || undefined);
await once(server, "listening");
console.log(`Kiskadee is running on port ${server.address().port}.`);
tick();

async function shutDown() {
  clearTimeout(timer);
  await Promise.all(runs);
  server.close();
  server.closeAllConnections();
  kiskadee.close();
  process.exit(0);
}
for (const signal of ["SIGTERM", "SIGINT"]) process.once(signal, shutDown);
