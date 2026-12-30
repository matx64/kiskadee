#!/usr/bin/env bash
# https://github.com/matx64/kiskadee/blob/main/docs/setup.md

main() {
  set -euo pipefail

  if ! command -v node >/dev/null || ! command -v npm >/dev/null; then
    echo "Kiskadee's setup needs Node.js 22.19 or later. Install it from https://nodejs.org, then run this again." >&2
    exit 1
  fi

  temporary=$(mktemp -d)
  trap 'rm -rf "$temporary"; { stty echo </dev/tty; } 2>/dev/null || true' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM HUP
  program > "$temporary/setup.mjs"
  KISKADEE_TEMPORARY="$temporary" node "$temporary/setup.mjs" "$@"
}

program() {
  cat <<'JS'
import { spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { parseEnv } from "node:util";

const REPOSITORY = "matx64/kiskadee";
const NO_DATABASE = "00000000-0000-0000-0000-000000000000";
const CHANNELS = {
  telegram: { label: "Telegram", secret: "TELEGRAM_BOT_TOKEN" },
  email: { label: "Email", secret: "RESEND_API_KEY" },
  discord: {
    label: "Discord",
    secret: "DISCORD_WEBHOOK_URL",
    help: "In the settings of the Discord channel, open Integrations > Webhooks, create one and copy its URL.",
    url: /^https:\/\/([a-z]+\.)?discord(app)?\.com\/api\/webhooks\/\d+\/[\w-]+(\?thread_id=\d+)?$/,
  },
  slack: {
    label: "Slack",
    secret: "SLACK_WEBHOOK_URL",
    help: "Create an app with an incoming webhook and copy its URL: https://api.slack.com/messaging/webhooks",
    url: /^https:\/\/hooks\.slack(-gov)?\.com\/\S+$/,
  },
  webhook: {
    label: "Another service, by webhook",
    secret: "WEBHOOK_URL",
    help: 'Kiskadee sends a POST request with {"title": "...", "message": "..."} as JSON.',
    url: /^https?:\/\/[^\s"'`#]+$/,
  },
};
const SECRETS = [...Object.values(CHANNELS).map(({ secret }) => secret), "KISKADEE_KEY"];
const SECRET_IN_HEADER = /\$\{([A-Z][A-Z0-9_]*)\}/g;
const temporary = process.env.KISKADEE_TEMPORARY;

class Stop extends Error {}
const stop = (message) => {
  throw new Stop(message);
};
const say = (text = "") => console.log(text);
const step = (text) => say(`\n${bold(text)}`);
const bold = (text) => (process.stdout.isTTY ? `\x1b[1m${text}\x1b[0m` : text);

function openTerminal() {
  if (process.env.KISKADEE_NONINTERACTIVE) return null;
  try {
    return fs.openSync("/dev/tty", "r+");
  } catch {
    return null;
  }
}
const terminal = openTerminal();

function ask(question, { secret = false } = {}) {
  fs.writeSync(terminal, `${question} `);
  if (secret) spawnSync("stty", ["-echo"], { stdio: [terminal, "ignore", "ignore"] });
  const buffer = Buffer.alloc(4096);
  const length = fs.readSync(terminal, buffer);
  if (secret) {
    spawnSync("stty", ["echo"], { stdio: [terminal, "ignore", "ignore"] });
    fs.writeSync(terminal, "\n");
  }
  if (length === 0) stop("Setup canceled.");
  return buffer.toString("utf8", 0, length).trim();
}

function confirm(question, fallback = true) {
  const answer = ask(`${question} ${fallback ? "[Y/n]" : "[y/N]"}`).toLowerCase();
  return answer === "" ? fallback : answer.startsWith("y");
}

const read = (file) => (fs.existsSync(file) ? fs.readFileSync(file, "utf8") : null);

function wrangler(args, { show = false, env = {} } = {}) {
  const result = spawnSync(path.resolve("node_modules/.bin/wrangler"), args, {
    env: { ...process.env, WRANGLER_HIDE_BANNER: "true", ...env },
    stdio: show ? [terminal ?? "ignore", "inherit", "inherit"] : ["ignore", "pipe", "pipe"],
    encoding: "utf8",
  });
  if (result.error) stop(`Wrangler didn't start: ${result.error.message}`);
  return { ok: result.status === 0, out: result.stdout ?? "", all: `${result.stdout ?? ""}${result.stderr ?? ""}` };
}

function wranglerOrStop(args, what) {
  const result = wrangler(args);
  if (!result.ok) stop(`${what} failed:\n${result.all.trim()}`);
  return result.out;
}

function checkNode() {
  const [major, minor] = process.versions.node.split(".").map(Number);
  if (major < 22 || (major === 22 && minor < 19)) {
    stop(`Kiskadee's setup needs Node.js 22.19 or later. This is ${process.versions.node}.`);
  }
}

const isKiskadee = (folder) =>
  fs.existsSync(path.join(folder, "kiskadee.toml")) ||
  (read(path.join(folder, "worker.js")) ?? "").includes('from "kiskadee"');

function enterFolder() {
  const folder = path.resolve(process.argv[2] ?? (isKiskadee(".") ? "." : "kiskadee"));
  if (fs.existsSync(folder) && !fs.statSync(folder).isDirectory()) stop(`${folder} is a file.`);
  fs.mkdirSync(folder, { recursive: true });
  if (!isKiskadee(folder) && fs.readdirSync(folder).some((file) => !file.startsWith("."))) {
    stop(`${folder} has other files in it. Pass another folder: bash -s -- my-folder`);
  }
  process.chdir(folder);
  if (!terminal && !fs.existsSync("kiskadee.toml")) {
    stop(
      `There is no terminal to ask questions in, and ${folder} has no kiskadee.toml.\n` +
        "Write kiskadee.toml and .env there, then run this again: " +
        `https://github.com/${REPOSITORY}/blob/main/docs/setup.md`,
    );
  }
  return folder;
}

async function request(url, method = "GET") {
  for (let attempt = 1; ; attempt++) {
    let response;
    let problem;
    try {
      response = await fetch(url, { method, signal: AbortSignal.timeout(30_000) });
      const text = await response.text();
      if (response.ok) return { address: response.url, text };
      problem = `HTTP ${response.status}`;
    } catch (error) {
      problem = error.cause?.message || error.message;
    }
    const final = response?.status >= 400 && response.status < 500 && ![408, 429].includes(response.status);
    if (final || attempt === 4) return { problem };
    await sleep(1000 * 2 ** (attempt - 1));
  }
}

async function download(url, method) {
  const { text, problem } = await request(url, method);
  return text ?? stop(`Download failed (${problem}): ${url}`);
}

async function latest() {
  const { address } = await request(`https://github.com/${REPOSITORY}/releases/latest`, "HEAD");
  return address?.match(/\/tag\/v([^/]+)$/)?.[1];
}

function isNewer(version, than) {
  const [a, b] = [version, than].map((text) => text.split(".").map((part) => Number.parseInt(part, 10)));
  const index = a.findIndex((part, position) => part !== b[position]);
  return index >= 0 && a[index] > b[index];
}

function wantedVersion() {
  const wanted = process.env.KISKADEE_VERSION?.replace(/^v/, "");
  return wanted && wanted !== "latest" ? wanted : latest();
}

async function update() {
  const manifest = read("package.json");
  const [current, installed] = manifest.match(/https:[^"]+\/releases\/download\/v([^/"]+)\/kiskadee-[^"]+/) ?? [];
  if (!installed) return;
  const chosen = Boolean(process.env.KISKADEE_VERSION);
  const version = await wantedVersion();
  if (!version && chosen) say(`GitHub didn't return the latest release. Kiskadee stays on ${installed}.`);
  if (!version || version === installed) return;
  if (!chosen) {
    if (!isNewer(version, installed)) return;
    if (!terminal) {
      say(`Kiskadee ${version} is available. This folder has ${installed}. To update it, set KISKADEE_VERSION=latest.`);
      return;
    }
    if (!confirm(`Kiskadee ${version} is available. This folder has ${installed}. Update it?`)) return;
  }
  const url = `https://github.com/${REPOSITORY}/releases/download/v${version}/kiskadee-${version}.tgz`;
  await download(url, "HEAD");
  fs.writeFileSync("package.json", manifest.replace(current, () => url));
  say(`Updating Kiskadee from ${installed} to ${version}.`);
}

function applyName() {
  const name = process.env.KISKADEE_NAME;
  const settings = read("wrangler.toml");
  if (!name) return;
  if (!settings.includes(NO_DATABASE)) {
    if (setting("name") === name) return;
    stop(
      `${process.cwd()} already holds the install "${setting("name")}". ` +
        `For "${name}", pass another folder: bash -s -- ${name}`,
    );
  }
  if (!/^[a-z0-9][a-z0-9-]{0,53}$/.test(name)) {
    stop("KISKADEE_NAME: use lowercase letters, digits and `-`.");
  }
  fs.writeFileSync(
    "wrangler.toml",
    settings.replace(/^name = ".*"$/m, `name = "${name}"`).replace(/^database_name = ".*"$/m, `database_name = "${name}"`),
  );
}

async function addFiles() {
  const missing = ["package.json", "worker.js", "wrangler.toml"].filter((f) => !fs.existsSync(f));
  if (missing.length > 0) {
    const version =
      (await wantedVersion()) ?? stop("GitHub didn't return the latest release of Kiskadee. Try again.");
    const files = await Promise.all(
      missing.map(async (file) => {
        const url = `https://raw.githubusercontent.com/${REPOSITORY}/v${version}/example/${file}`;
        return [file, await download(url)];
      }),
    );
    for (const [file, text] of files) fs.writeFileSync(file, text);
  }
  applyName();
  if (!missing.includes("package.json")) await update();
  const ignored = read(".gitignore") ?? "";
  const lines = ignored.split(/\r?\n/).map((line) => line.replace(/^\/|\/$/g, ""));
  const add = ["node_modules/", ".wrangler/", ".env", ".dev.vars"].filter(
    (entry) => !lines.includes(entry.replace(/\/$/, "")),
  );
  if (add.length > 0) {
    const start = ignored && !ignored.endsWith("\n") ? `${ignored}\n` : ignored;
    fs.writeFileSync(".gitignore", `${start}${add.join("\n")}\n`);
  }
  say("Installing Kiskadee and Wrangler. This can take a minute.");
  const npm = spawnSync("npm", ["install", "--no-fund", "--no-audit", "--no-progress", "--no-update-notifier", "--loglevel=error"], {
    stdio: ["ignore", "inherit", "inherit"],
  });
  if (npm.status !== 0) stop("npm install failed.");
}

function setting(name) {
  const value = read("wrangler.toml").match(new RegExp(`^${name}\\s*=\\s*"([^"]*)"`, "m"))?.[1];
  return value ?? stop(`wrangler.toml has no ${name}.`);
}

function signIn() {
  const who = () => {
    const { out, all } = wrangler(["whoami", "--json"]);
    try {
      return JSON.parse(out);
    } catch {
      if (/not logged in|not authenticated/i.test(all)) return { loggedIn: false };
      return stop(`Wrangler couldn't check your Cloudflare login:\n${all.trim()}`);
    }
  };
  let user = who();
  if (!user.loggedIn) {
    if (process.env.CLOUDFLARE_API_TOKEN) stop("Cloudflare refused CLOUDFLARE_API_TOKEN.");
    if (!terminal) {
      stop(
        "You aren't signed in to Cloudflare. Run `npx wrangler login` in this folder, " +
          "or set CLOUDFLARE_API_TOKEN, then run this again.",
      );
    }
    say("Your browser opens so you can allow Wrangler, Cloudflare's command line tool.");
    wrangler(["login"], { show: true });
    user = who();
    if (!user.loggedIn) stop("The Cloudflare login didn't finish. Run this again to retry.");
  }

  const accounts = user.accounts ?? [];
  const settings = read("wrangler.toml");
  const saved = settings.match(/^account_id\s*=\s*"([^"]*)"/m)?.[1];
  const wanted = process.env.CLOUDFLARE_ACCOUNT_ID;
  const save = (id) => {
    const rest = settings.replace(/^account_id\s*=.*\n/m, "");
    fs.writeFileSync("wrangler.toml", `account_id = "${id}"\n${rest}`);
  };
  if (wanted && wanted !== saved) {
    if (saved && !settings.includes(NO_DATABASE)) {
      stop(`This install is in the Cloudflare account ${saved}, but CLOUDFLARE_ACCOUNT_ID is ${wanted}.`);
    }
    if (accounts.length > 0 && !accounts.some(({ id }) => id === wanted)) {
      stop(`Your Cloudflare login has no access to the account in CLOUDFLARE_ACCOUNT_ID, ${wanted}.`);
    }
    return save(wanted);
  }
  if (saved) return;
  if (accounts.length < 2) return;
  const list = accounts.map(({ name, id }, index) => `  ${index + 1}. ${name} (${id})`).join("\n");
  if (!terminal) {
    stop(`You have more than one Cloudflare account. Set CLOUDFLARE_ACCOUNT_ID to one of:\n${list}`);
  }
  say(`Your Cloudflare accounts:\n${list}`);
  let account;
  while (!account) account = accounts[Number(ask("Which one should run Kiskadee? Number:")) - 1];
  save(account.id);
}

function deployedSecrets(name) {
  const result = wrangler(["secret", "list", "--name", name, "--format", "json"]);
  if (result.ok) return JSON.parse(result.out).map((secret) => secret.name);
  if (/not found|10007/.test(result.all)) return null;
  return stop(`Wrangler couldn't look for the Worker "${name}":\n${result.all.trim()}`);
}

function findDatabase(name) {
  return JSON.parse(wranglerOrStop(["d1", "list", "--json"], "Listing your D1 databases")).find(
    (database) => database.name === name,
  )?.uuid;
}

function refuseToReplace(name, database, deployed) {
  const existing = findDatabase(database);
  if (deployed === null && !existing) return;
  const what = deployed === null ? `a D1 database named "${database}"` : `a Worker named "${name}"`;
  stop(
    `Your account already has ${what}, and this folder isn't connected to it. Nothing was changed.\n` +
      "To update that install, run this in its own folder" +
      (existing ? `, or set database_id = "${existing}" in wrangler.toml.` : ".") +
      "\nTo install a second one, use another folder and set KISKADEE_NAME to another name.",
  );
}

async function telegram(method, token) {
  try {
    const response = await fetch(`https://api.telegram.org/bot${token}/${method}`);
    return await response.json();
  } catch {
    return { ok: false, description: "Telegram didn't answer" };
  }
}

async function askTelegram(secrets) {
  let bot;
  while (!bot) {
    secrets.TELEGRAM_BOT_TOKEN ||= ask("Bot token (hidden):", { secret: true });
    const result = /^\d+:[\w-]+$/.test(secrets.TELEGRAM_BOT_TOKEN)
      ? await telegram("getMe", secrets.TELEGRAM_BOT_TOKEN)
      : { description: "that isn't a bot token" };
    if (result.ok) bot = result.result.username;
    else {
      say(`Telegram refused it: ${result.description}. Paste it again.`);
      secrets.TELEGRAM_BOT_TOKEN = "";
    }
  }
  say(`Open https://t.me/${bot} and send it any message.`);
  for (;;) {
    const answer = ask("Press Enter when it's sent, or type a chat id or @channel:");
    if (/^-?\d+$/.test(answer)) return answer;
    if (/^@\w+$/.test(answer)) return JSON.stringify(answer);
    if (answer !== "") continue;
    const updates = await telegram("getUpdates", secrets.TELEGRAM_BOT_TOKEN);
    if (!updates.ok) {
      say(`Telegram didn't return the messages: ${updates.description}. Type the chat id.`);
      continue;
    }
    const chat = updates.result.map((u) => (u.message ?? u.channel_post)?.chat).filter(Boolean).at(-1);
    if (!chat) {
      say("The bot has no new messages yet.");
      continue;
    }
    const name = chat.title ?? [chat.first_name, chat.last_name].filter(Boolean).join(" ");
    if (confirm(`Send alerts to ${name}?`)) return String(chat.id);
  }
}

function askEmail(secrets) {
  while (!secrets.RESEND_API_KEY) {
    const key = ask("Resend API key (hidden):", { secret: true });
    if (/^re_\S+$/.test(key)) secrets.RESEND_API_KEY = key;
    else say('A Resend key starts with "re_".');
  }
  const address = (question) => {
    for (;;) {
      const answer = ask(question);
      if (/^[^\s@<>,]+@[^\s@<>,]+\.[^\s@<>,]+$/.test(answer)) return answer;
      say("Type one address, such as you@example.com.");
    }
  };
  return {
    from: address("Send from (an address on your Resend domain):"),
    to: address("Send to:"),
  };
}

function askWebhook({ label, secret, help, url }, secrets) {
  say(help);
  while (!url.test(secrets[secret])) {
    if (secrets[secret]) say(`That isn't a webhook URL for ${label}.`);
    secrets[secret] = ask("Webhook URL (hidden):", { secret: true });
  }
}

function askChannels() {
  const names = Object.keys(CHANNELS);
  say("Where do you want to get alerts?");
  names.forEach((name, index) => say(`  ${index + 1}. ${CHANNELS[name].label}`));
  for (;;) {
    const answers = ask("One or more numbers, such as 1 or 1,3:").split(/[\s,]+/).filter(Boolean);
    const chosen = answers.map((answer) => names[Number(answer) - 1]);
    if (chosen.length > 0 && chosen.every(Boolean)) return names.filter((name) => chosen.includes(name));
  }
}

function identifier(text, used) {
  const base =
    text
      .normalize("NFKD")
      .replace(/[\u0300-\u036f]/g, "")
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .slice(0, 56)
      .replace(/^-+|-+$/g, "") || "monitor";
  let id = base;
  for (let n = 2; used.has(id); n++) id = `${base}-${n}`;
  used.add(id);
  return id;
}

async function checkSite(text) {
  let url;
  try {
    url = new URL(/^[a-z]+:\/\//i.test(text) ? text : `https://${text}`);
  } catch {
    say("That isn't a URL.");
    return null;
  }
  if (!/^https?:$/.test(url.protocol) || url.username || url.password) {
    say("Use an http or https URL without a username or password.");
    return null;
  }
  for (let hops = 0; hops < 5; hops++) {
    let response;
    try {
      response = await fetch(url, { redirect: "manual", signal: AbortSignal.timeout(10_000) });
      await response.body?.cancel();
    } catch {
      return confirm(`${url} doesn't answer from this computer. Add it anyway?`, false) ? url : null;
    }
    const location = response.headers.get("location");
    if (response.status >= 300 && response.status < 400 && location) {
      const next = new URL(location, url);
      if (!confirm(`${url} redirects to ${next}. Monitor that one?`)) return null;
      url = next;
      continue;
    }
    if (response.ok) return url;
    return confirm(`${url} returns ${response.status}, not 2xx. Add it anyway?`, false) ? url : null;
  }
  say("That URL redirects too many times.");
  return null;
}

async function askSites(used) {
  step("Sites");
  say("Kiskadee requests each URL every minute.");
  const sections = [];
  for (;;) {
    const answer = ask("Site URL (Enter to finish):");
    if (!answer) return sections;
    const url = await checkSite(answer);
    if (!url) continue;
    const name = `${url.host}${url.pathname}`.replace(/^www\./, "").replace(/\/$/, "").slice(0, 100);
    sections.push(
      `[[site]]\nid = "${identifier(name, used)}"\nname = ${JSON.stringify(name)}\nurl = ${JSON.stringify(url.href)}\n`,
    );
  }
}

function askJobs(used) {
  step("Jobs");
  say("A backup or cron job calls a URL when it finishes. Kiskadee alerts you when the call is late.");
  const sections = [];
  for (;;) {
    const name = ask("Job name (Enter to finish):").slice(0, 100);
    if (!name) return sections;
    let schedule;
    while (!schedule) {
      const answer = ask("How often does it run? Such as 1h, 1d or 0 3 * * *:");
      if (/^[1-9]\d*(m|h|d)$/.test(answer)) schedule = `every = "${answer}"`;
      else if (/^[\w*,/-]+( +[\w*,/-]+){4}$/.test(answer)) schedule = `cron = "${answer}"`;
    }
    sections.push(
      `[[job]]\nid = "${identifier(name, used)}"\nname = ${JSON.stringify(name)}\n${schedule}\n`,
    );
  }
}

async function askMonitors() {
  const used = new Set();
  for (;;) {
    const monitors = [...(await askSites(used)), ...askJobs(used)];
    if (monitors.length > 0) return monitors;
    say("Add at least one site or job.");
  }
}

function askTimezone() {
  const detected = Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  step("Time zone");
  for (;;) {
    const answer = ask(`Time zone for messages and job schedules [${detected}]:`) || detected;
    try {
      Intl.DateTimeFormat("en", { timeZone: answer });
      if (/^[A-Za-z]/.test(answer)) return answer;
    } catch {}
    say("Type a name such as America/Sao_Paulo or UTC.");
  }
}

async function askConfig(secrets) {
  step("Alerts");
  const channels = [];
  for (const name of askChannels()) {
    say(`\n${CHANNELS[name].label}`);
    if (name === "telegram") {
      say("Create a bot with https://t.me/BotFather and copy its token.");
      channels.push(`[telegram]\nchat_id = ${await askTelegram(secrets)}\n`);
    } else if (name === "email") {
      say("You need a free Resend account, a verified domain and an API key: https://resend.com");
      const { from, to } = askEmail(secrets);
      channels.push(`[email]\nfrom = ${JSON.stringify(`Kiskadee <${from}>`)}\nto = [${JSON.stringify(to)}]\n`);
    } else {
      askWebhook(CHANNELS[name], secrets);
      channels.push(`[${name}]\n`);
    }
  }
  const monitors = await askMonitors();
  const timezone = askTimezone();
  const sections = [`timezone = ${JSON.stringify(timezone)}\n`, ...channels];
  fs.writeFileSync("kiskadee.toml", [...sections, ...monitors].join("\n"));
}

function headerSecrets() {
  const names = new Set();
  let table = "";
  for (const line of (read("kiskadee.toml") ?? "").split(/\r?\n/)) {
    const text = line.replace(/("(?:\\.|[^"\\])*"|'[^']*')|#.*$/g, (_, quoted) => quoted ?? "");
    table = text.match(/^\s*\[+\s*([^\]]*?)\s*\]/)?.[1] ?? table;
    if (table !== "site.headers" && /^\s*(name|url|contains)\s*=/.test(text)) continue;
    for (const [, name] of text.matchAll(SECRET_IN_HEADER)) names.add(name);
  }
  return [...names];
}

function loadSecrets() {
  const values = parseEnv(read(".env") ?? "");
  return Object.fromEntries([...SECRETS, ...headerSecrets()].map((name) => [name, values[name]?.trim() ?? ""]));
}

function secretLine(name, value) {
  if (!/["'`#\\\s]/.test(value)) return `${name}=${value}`;
  const quoted = ["'", "`", '"'].map((quote) => `${name}=${quote}${value}${quote}`);
  return (
    quoted.find((line) => parseEnv(line)[name] === value) ??
    stop(`${name} has a mix of quotes that .env can't store. Use another value.`)
  );
}

function saveSecrets(secrets) {
  const current = parseEnv(read(".env") ?? "");
  let text = read(".env") ?? "";
  for (const name of Object.keys(secrets)) {
    if (!secrets[name] || current[name]?.trim() === secrets[name]) continue;
    const line = secretLine(name, secrets[name]);
    const existing = new RegExp(`^${name}\\s*=.*$`, "m");
    if (existing.test(text)) text = text.replace(existing, () => line);
    else text += `${text && !text.endsWith("\n") ? "\n" : ""}${line}\n`;
  }
  fs.writeFileSync(".env", text, { mode: 0o600 });
  fs.chmodSync(".env", 0o600);
}

async function completeSecrets(secrets, deployed) {
  const config = read("kiskadee.toml");
  const missing = Object.entries(CHANNELS)
    .filter(
      ([section, { secret }]) =>
        new RegExp(`^\\s*\\[${section}\\]`, "m").test(config) &&
        !secrets[secret] &&
        !deployed?.includes(secret),
    )
    .map(([, channel]) => channel);
  for (const secret of headerSecrets()) {
    if (!secrets[secret] && !deployed?.includes(secret) && !missing.some((known) => known.secret === secret)) {
      missing.push({ secret });
    }
  }
  if (missing.length > 0 && !terminal) {
    stop(`Add ${missing.map(({ secret }) => secret).join(", ")} to ${path.resolve(".env")}, then run this again.`);
  }
  for (const [section, { label, secret, url }] of Object.entries(CHANNELS)) {
    const used = new RegExp(`^\\s*\\[${section}\\]`, "m").test(config);
    if (used && url && secrets[secret] && !url.test(secrets[secret])) {
      say(`${secret} doesn't look like a webhook URL for ${label}. Send a test from the Alerts page to check it.`);
    }
  }
  for (const channel of missing) {
    if (channel.url) {
      say(`\n${channel.label}`);
      askWebhook(channel, secrets);
    }
    while (!secrets[channel.secret]) {
      secrets[channel.secret] = ask(`${channel.secret} (hidden):`, { secret: true });
    }
  }
  if (secrets.KISKADEE_KEY && secrets.KISKADEE_KEY.length < 32) {
    stop("KISKADEE_KEY needs at least 32 characters. Leave it empty in .env to generate one.");
  }
  if (!secrets.KISKADEE_KEY && !deployed?.includes("KISKADEE_KEY")) {
    secrets.KISKADEE_KEY = randomBytes(32).toString("hex");
  }
  saveSecrets(secrets);
}

function createDatabase(name) {
  wranglerOrStop(["d1", "create", name], "Creating the database");
  const id = findDatabase(name) ?? stop(`Cloudflare didn't list the new database "${name}".`);
  fs.writeFileSync("wrangler.toml", read("wrangler.toml").replace(NO_DATABASE, id));
}

function deploy(secrets, deployed) {
  wranglerOrStop(["d1", "migrations", "apply", "DB", "--remote"], "Preparing the database");
  const args = ["deploy"];
  const values = Object.fromEntries(
    Object.entries(secrets).filter(
      ([name, value]) => value && !(name === "KISKADEE_KEY" && deployed?.includes(name)),
    ),
  );
  if (Object.keys(values).length > 0) {
    const file = path.join(temporary, "secrets.json");
    fs.writeFileSync(file, JSON.stringify(values), { mode: 0o600 });
    args.push("--secrets-file", file);
  }
  const output = path.join(temporary, "output.ndjson");
  const env = { WRANGLER_OUTPUT_FILE_PATH: output };
  if (!wrangler(args, { env }).ok && !wrangler(args, { env, show: true }).ok) stop("The deploy failed. Fix the error above, then run this again in the same folder.");
  const target = (read(output) ?? "")
    .split("\n")
    .filter(Boolean)
    .map((line) => JSON.parse(line))
    .findLast((entry) => entry.type === "deploy")
    ?.targets?.find((entry) => /^(https?:\/\/)?[\w.-]+\.[a-z]+(\s|$|\/)/i.test(entry));
  if (!target) return null;
  const address = target.split(/\s/)[0].replace(/\/$/, "");
  return address.startsWith("http") ? address : `https://${address}`;
}

async function sendTest(url, key) {
  step("Sending a test alert");
  let problem;
  for (let attempt = 0; attempt < 24; attempt++) {
    if (attempt > 0) await sleep(5000);
    let response;
    let results;
    try {
      response = await fetch(`${url}/api/test`, {
        method: "POST",
        headers: { authorization: `Bearer ${key}` },
        signal: AbortSignal.timeout(30_000),
      });
      results = JSON.parse(await response.text());
    } catch (error) {
      problem = response ? `HTTP ${response.status}` : (error.cause?.message ?? error.message);
      if (response?.status === 401) {
        say("Kiskadee refused the key.");
        return false;
      }
      continue;
    }
    for (const [channel, result] of Object.entries(results)) say(`${channel}: ${result}`);
    if (response.ok) say("Check that it arrived.");
    else {
      say("Fix the channel in kiskadee.toml or .env and run this again. Then send a test from the Alerts page.");
    }
    return true;
  }
  say(`${url} doesn't answer yet (${problem}). Send a test from its Alerts page later.`);
  return true;
}

async function run() {
  checkNode();
  const folder = enterFolder();
  step(`Setting up Kiskadee in ${folder}`);
  await addFiles();
  signIn();

  const name = setting("name");
  const database = setting("database_name");
  const fresh = setting("database_id") === NO_DATABASE;
  const deployed = deployedSecrets(name);
  if (fresh) refuseToReplace(name, database, deployed);

  const secrets = loadSecrets();
  if (!fs.existsSync("kiskadee.toml")) await askConfig(secrets);
  await completeSecrets(secrets, deployed);

  step("Deploying");
  const unfinished = ".wrangler/setup-unfinished";
  if (deployed === null) {
    fs.mkdirSync(".wrangler", { recursive: true });
    fs.writeFileSync(unfinished, "");
  }
  const first = fs.existsSync(unfinished);
  if (fresh) createDatabase(database);
  const url = deploy(secrets, deployed);
  let keyWorks = Boolean(secrets.KISKADEE_KEY);
  if (url && first && keyWorks) keyWorks = await sendTest(url, secrets.KISKADEE_KEY);

  step("Done");
  if (url) say(`Dashboard: ${url}`);
  else say("Wrangler didn't return an address. Find it in the Cloudflare dashboard, under Workers.");
  if (first && keyWorks) {
    say(terminal && process.stdout.isTTY ? `Key: ${secrets.KISKADEE_KEY}` : "Key: KISKADEE_KEY in .env");
    say("Keep a copy of the key. The ping URLs of your jobs depend on it.");
  } else if (first) {
    say("Key: .env doesn't have the deployed KISKADEE_KEY. If you lost it, set a new one with");
    say("`npx wrangler secret put KISKADEE_KEY` and put the same value in .env.");
  }
  if (first) say("Cloudflare can take up to 15 minutes to start the first check.");
  if (/^\s*\[\[job\]\]/m.test(read("kiskadee.toml"))) {
    say("The page of each job shows the URL it must call.");
  }
  say(`After you edit kiskadee.toml, run \`npm run deploy\` in ${folder}.`);
  fs.rmSync(unfinished, { force: true });
}

try {
  await run();
} catch (error) {
  if (!(error instanceof Stop)) throw error;
  console.error(`\n${error.message}`);
  process.exitCode = 1;
}
JS
}

{ main "$@"; exit; }
