#!/usr/bin/env bash
# https://github.com/matx64/kiskadee/blob/main/docs/setup.md

main() {
  set -euo pipefail

  image=ghcr.io/matx64/kiskadee:latest
  temporary=$(mktemp -d)
  trap 'rm -rf "$temporary"; { stty echo </dev/tty; } 2>/dev/null || true' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM HUP
  program > "$temporary/setup.mjs"
  export KISKADEE_TEMPORARY="$temporary"

  if has_node; then
    node "$temporary/setup.mjs" "$@"
  elif docker compose version >/dev/null 2>&1 && docker info >/dev/null 2>&1; then
    ask_in_docker "$@"
  else
    echo "Kiskadee's setup needs Node.js 22.19 or later, or Docker with Compose." >&2
    echo "Install Node.js from https://nodejs.org or Docker from https://docs.docker.com/engine/install/, then run this again." >&2
    echo "If you have Docker, check that \`docker info\` and \`docker compose version\` work for your user." >&2
    exit 1
  fi

  if [ -f "$temporary/docker-folder" ]; then
    start_docker "$(cat "$temporary/docker-folder")"
  fi
}

has_node() {
  command -v npm >/dev/null && node -e '
    const [major, minor] = process.versions.node.split(".").map(Number);
    process.exit(major > 22 || (major === 22 && minor >= 19) ? 0 : 1);
  ' 2>/dev/null
}

has_terminal() {
  [ -z "${KISKADEE_NONINTERACTIVE:-}" ] && { : </dev/tty; } 2>/dev/null
}

ask_in_docker() {
  local folder=$PWD zone options
  if [ $# -gt 0 ]; then
    mkdir -p -- "$1"
    folder=$(cd -- "$1" && pwd)
    set -- "$folder"
  fi
  if [ "$folder" = / ]; then
    echo "Kiskadee can't be set up in /. Run this in another folder." >&2
    exit 1
  fi
  zone=${TZ:-$(readlink /etc/localtime 2>/dev/null | sed -n 's|.*/zoneinfo/||p' || true)}
  options=(--rm --init -v "$folder:$folder" -w "$folder" -v "$temporary:$temporary" -e "TZ=${zone:-UTC}")
  options+=(-e KISKADEE_IN_DOCKER=1 -e KISKADEE_TEMPORARY -e KISKADEE_TARGET -e KISKADEE_VERSION -e KISKADEE_NONINTERACTIVE)
  if [[ $(docker info --format '{{.SecurityOptions}}') == *rootless* ]]; then
    options+=(--user 0:0)
  else
    options+=(--user "$(id -u):$(id -g)")
  fi
  if ! docker run "${options[@]}" "$image" test -f "$temporary/setup.mjs" </dev/null; then
    echo "Docker didn't run Kiskadee's image, or can't read $temporary." >&2
    echo "If the image is fine, set TMPDIR to a folder that Docker can read, such as one in your home folder, then run this again." >&2
    exit 1
  fi
  if has_terminal; then
    docker run -it "${options[@]}" "$image" node "$temporary/setup.mjs" "$@" </dev/tty
  else
    docker run "${options[@]}" "$image" node "$temporary/setup.mjs" "$@" </dev/null
  fi
}

start_docker() {
  local container project volume other unfinished=.setup-unfinished address first="" show="" ready=""
  cd -- "$1"
  container=$(docker compose ps -aq kiskadee)
  project=$(docker compose config | sed -n 's/^name: //p' | tr -d "\"'")
  volume=$(docker volume ls -q --filter "label=com.docker.compose.project=$project" --filter label=com.docker.compose.volume=data)
  if [ -n "$container" ]; then
    other=$(docker inspect --format '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' "$container")
    if [ -d "$other" ] && [ "$(cd -- "$other" && pwd -P)" != "$(pwd -P)" ]; then
      echo "Docker already runs a Kiskadee from $other, and that folder has the same name. Nothing was started." >&2
      echo "To update that install, run this in its folder. For a second one, rename $1 and run this again." >&2
      exit 1
    fi
  elif [ -z "$volume" ]; then
    touch "$unfinished"
  fi
  if [ -f "$temporary/docker-key" ]; then
    if [ -n "$container$volume" ]; then
      echo "Kiskadee already has data in Docker, but .env has no KISKADEE_KEY. A new key would change the ping URL of every job." >&2
      echo "Put the old key in $1/.env, then run this again." >&2
      if [ -n "$container" ]; then
        echo "To see the old key, run \`docker compose exec kiskadee printenv KISKADEE_KEY\` in that folder." >&2
      else
        echo "The data is in the Docker volume $volume. If it's from another install, rename $1 and run this again." >&2
      fi
      exit 1
    fi
    cat "$temporary/docker-key" >> .env
  fi
  if [ -f "$temporary/docker-pull" ]; then docker compose pull kiskadee; fi
  docker compose up -d --force-recreate kiskadee

  for _ in {1..30}; do
    if docker compose exec -T kiskadee node -e '
      fetch("http://127.0.0.1:8787/offline").then((r) => process.exit(r.ok ? 0 : 1), () => process.exit(1));
    ' </dev/null >/dev/null 2>&1; then
      ready=1
      break
    fi
    sleep 1
  done
  if [ -z "$ready" ]; then
    echo "Kiskadee didn't start. Its last messages:" >&2
    docker compose logs --no-log-prefix --tail 5 kiskadee >&2
    echo "Fix the error, then run this again in $1." >&2
    exit 1
  fi

  address=$(docker compose port kiskadee 8787 2>/dev/null || true)
  if [ -f "$unfinished" ]; then first=1; fi
  if [ -t 1 ] && has_terminal; then show=1; fi
  docker compose exec -T -e KISKADEE_FINISH="$1" -e KISKADEE_ADDRESS="$address" \
    -e KISKADEE_FIRST="$first" -e KISKADEE_SHOW_KEY="$show" \
    kiskadee node --input-type=module - < "$temporary/setup.mjs"
  rm -f "$unfinished"
}

program() {
  cat <<'JS'
import { spawn, spawnSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { setTimeout as sleep } from "node:timers/promises";
import { parseEnv } from "node:util";

const REPOSITORY = "matx64/kiskadee";
const IMAGE = `ghcr.io/${REPOSITORY}`;
const DOCS = `https://github.com/${REPOSITORY}/blob/main/docs/setup.md`;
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
const TARGETS = {
  cloudflare: { label: "Cloudflare, free and recommended", files: ["package.json", "worker.js", "wrangler.toml"] },
  docker: { label: "This machine, with Docker", files: ["compose.yaml"] },
  node: { label: "This machine, with Node.js", files: ["package.json"] },
};
const SECRETS = [...Object.values(CHANNELS).map(({ secret }) => secret), "KISKADEE_KEY"];
const SECRET_IN_HEADER = /\$\{([A-Z][A-Z0-9_]*)\}/g;
const temporary = process.env.KISKADEE_TEMPORARY;
let target;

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

const isKiskadee = (folder) =>
  fs.existsSync(path.join(folder, "kiskadee.toml")) ||
  (read(path.join(folder, "worker.js")) ?? "").includes('from "kiskadee"') ||
  (read(path.join(folder, "package.json")) ?? "").includes(`${REPOSITORY}/releases/download/`) ||
  (read(path.join(folder, "compose.yaml")) ?? "").includes(IMAGE);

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
        DOCS,
    );
  }
  return folder;
}

function installedTarget() {
  const settings = read("wrangler.toml");
  if (settings && !settings.includes(NO_DATABASE)) return "cloudflare";
  if (fs.existsSync("data/kiskadee.db")) return "node";
  if (settings) return null;
  if (read("compose.yaml")?.includes(IMAGE)) return "docker";
  if (fs.existsSync("worker.js")) return null;
  return read("package.json")?.includes(`${REPOSITORY}/releases/download/`) ? "node" : null;
}

function askTarget() {
  if (!terminal) {
    if (!read("compose.yaml")?.includes(IMAGE)) return "cloudflare";
    stop(`This folder has files for Cloudflare and for Docker. Set KISKADEE_TARGET to ${Object.keys(TARGETS).join(", ")}.`);
  }
  const names = Object.keys(TARGETS);
  say("Where should Kiskadee run?");
  names.forEach((name, index) => say(`  ${index + 1}. ${TARGETS[name].label}`));
  say("On this machine, it can't alert you when the machine itself stops.");
  for (;;) {
    const name = names[Number(ask("Number:")) - 1];
    if (name) return name;
  }
}

function chooseTarget() {
  const wanted = process.env.KISKADEE_TARGET;
  if (wanted && !Object.hasOwn(TARGETS, wanted)) {
    stop(`KISKADEE_TARGET: use ${Object.keys(TARGETS).join(", ")}.`);
  }
  const installed = installedTarget();
  if (wanted && installed && wanted !== installed) {
    stop(`${process.cwd()} already holds an install for ${installed}. For ${wanted}, use another folder.`);
  }
  target = wanted || installed || askTarget();
  const inDocker = Boolean(process.env.KISKADEE_IN_DOCKER);
  if (target === "cloudflare" && inDocker) {
    stop("To set up Cloudflare, install Node.js 22.19 or later from https://nodejs.org, then run this again.");
  }
  if (target === "node") {
    const [major, minor] = process.versions.node.split(".").map(Number);
    if (inDocker || major < 24 || (major === 24 && minor < 15)) {
      stop("To run Kiskadee without Docker, install Node.js 24.15 or later from https://nodejs.org, then run this again.");
    }
  }
  if (target === "docker" && !inDocker) {
    for (const args of [["compose", "version"], ["info"]]) {
      const { status, stderr } = spawnSync("docker", args, { encoding: "utf8" });
      if (status !== 0) {
        stop(
          `\`docker ${args.join(" ")}\` doesn't work for your user. ` +
            `Install or fix Docker, then run this again: https://docs.docker.com/engine/install/\n${stderr?.trim() ?? ""}`,
        );
      }
    }
  }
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

async function chooseImage(isNew) {
  const compose = read("compose.yaml");
  const chosen = process.env.KISKADEE_VERSION;
  if (chosen) {
    const tag = chosen === "latest" ? chosen : `v${await wantedVersion()}`;
    fs.writeFileSync("compose.yaml", compose.replace(/(ghcr\.io\/matx64\/kiskadee):[\w.-]+/, `$1:${tag}`));
  } else if (!isNew && !(compose.includes(`${IMAGE}:latest`) && terminal && confirm("Update Kiskadee to the latest version?"))) {
    return;
  }
  fs.writeFileSync(path.join(temporary, "docker-pull"), "");
}

async function addFiles() {
  const missing = TARGETS[target].files.filter((f) => !fs.existsSync(f));
  if (missing.length > 0) {
    const version =
      (await wantedVersion()) ?? stop("GitHub didn't return the latest release of Kiskadee. Try again.");
    const files = await Promise.all(
      missing.map(async (file) => {
        const url = `https://raw.githubusercontent.com/${REPOSITORY}/v${version}/example/${file}`;
        return [file, await download(url)];
      }),
    );
    if (target === "docker") saveSecrets(loadSecrets(), { requote: true });
    for (const [file, text] of files) fs.writeFileSync(file, text);
  }
  if (target === "cloudflare") applyName();
  if (target === "docker") await chooseImage(missing.length > 0 || !loadSecrets().KISKADEE_KEY);
  else if (!missing.includes("package.json")) await update();
  const ignored = read(".gitignore") ?? "";
  const lines = ignored.split(/\r?\n/).map((line) => line.replace(/^\/|\/$/g, ""));
  const add = ["node_modules/", ".wrangler/", ".env", ".dev.vars", "data/"].filter(
    (entry) => !lines.includes(entry.replace(/\/$/, "")),
  );
  if (add.length > 0) {
    const start = ignored && !ignored.endsWith("\n") ? `${ignored}\n` : ignored;
    fs.writeFileSync(".gitignore", `${start}${add.join("\n")}\n`);
  }
  if (target === "docker") return;
  const server = target === "node";
  say(`Installing Kiskadee${server ? "" : " and Wrangler"}. This can take a minute.`);
  const npm = spawnSync("npm", ["install", ...(server ? ["--omit=dev"] : []), "--no-fund", "--no-audit", "--no-progress", "--no-update-notifier", "--loglevel=error"], {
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
  if (target === "docker" && /^(localhost|127\..*|\[::1\])$/.test(url.hostname)) {
    say("Inside Docker, that address is Kiskadee's own container. Use the network address of this machine.");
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
  if (!/["'`#$\\\s]/.test(value)) return `${name}=${value}`;
  const quotes = target === "docker" ? ["'", ...(/[$\\]/.test(value) ? [] : ['"'])] : ["'", "`", '"'];
  const quoted = quotes.map((quote) => `${name}=${quote}${value}${quote}`);
  return (
    quoted.find((line) => parseEnv(line)[name] === value) ??
    stop(`${name} has a mix of quotes that .env can't store. Use another value.`)
  );
}

function saveSecrets(secrets, { requote = false } = {}) {
  const current = parseEnv(read(".env") ?? "");
  let text = read(".env") ?? "";
  for (const name of Object.keys(secrets)) {
    if (!secrets[name]) continue;
    if (!requote && current[name]?.trim() === secrets[name]) continue;
    const line = secretLine(name, secrets[name]);
    const existing = new RegExp(`^${name}\\s*=.*$`, "m");
    if (existing.test(text)) text = text.replace(existing, () => line);
    else text += `${text && !text.endsWith("\n") ? "\n" : ""}${line}\n`;
  }
  if (target === "docker" && !secrets.KISKADEE_KEY) {
    text = text.replace(/^KISKADEE_KEY\s*=.*\n?/m, "").replace(/([^\n])$/, "$1\n");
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
    if (target === "node" && fs.existsSync("data/kiskadee.db")) {
      stop(
        "Kiskadee already has data here, but .env has no KISKADEE_KEY. A new key would change the ping URL of every job.\n" +
          `Put the old key in ${path.resolve(".env")}, then run this again.`,
      );
    }
    const key = randomBytes(32).toString("hex");
    if (target === "docker") fs.writeFileSync(path.join(temporary, "docker-key"), `KISKADEE_KEY=${key}\n`, { mode: 0o600 });
    else secrets.KISKADEE_KEY = key;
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

async function tryServer(key) {
  const server = spawn(process.execPath, ["--disable-warning=ExperimentalWarning", "node_modules/kiskadee/server.js"], {
    env: { ...process.env, HOST: "127.0.0.1", KISKADEE_KEY: key },
    stdio: ["ignore", "pipe", "pipe"],
  });
  const exited = new Promise((resolve) => server.once("close", resolve));
  let output = "";
  const port = new Promise((resolve) => {
    const collect = (chunk) => {
      output += chunk;
      const started = output.match(/running on port (\d+)/)?.[1];
      if (started) resolve(started);
    };
    server.stdout.on("data", collect);
    server.stderr.on("data", collect);
  });
  try {
    const started = await Promise.race([port, exited.then(() => null)]);
    if (!started) stop(`Kiskadee didn't start:\n${output.trim()}\nFix the error, then run this again in the same folder.`);
    await sendTest(`http://127.0.0.1:${started}`, key);
    return started;
  } finally {
    server.kill();
    await exited;
  }
}

function findService(folder) {
  const real = (file) => (file && fs.existsSync(file) ? fs.realpathSync(file) : file);
  const id = identifier(path.basename(folder), new Set());
  const base = id.startsWith("kiskadee") ? id : `kiskadee-${id}`;
  for (let n = 1; ; n++) {
    const service = n === 1 ? base : `${base}-${n}`;
    const unit = read(`/etc/systemd/system/${service}.service`);
    if (unit === null) return { service, installed: false };
    const directory = unit.match(/^WorkingDirectory=(.*)$/m)?.[1].replaceAll("%%", "%");
    if (real(directory) === real(folder)) return { service, installed: true };
  }
}

function writeService(folder, file) {
  const escape = (text) => text.replaceAll("%", "%%");
  const quote = (text) => escape(JSON.stringify(text)).replaceAll("$", "$$$$");
  fs.writeFileSync(
    file,
    `[Unit]
Description=Kiskadee
Wants=network-online.target
After=network-online.target

[Service]
User=${os.userInfo().username}
WorkingDirectory=${escape(folder)}
ExecStart=${quote(process.execPath)} --disable-warning=ExperimentalWarning node_modules/kiskadee/server.js
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
`,
  );
}

function sayServerDone({ first, address, key }) {
  const port = address.split(":").at(-1);
  const local = address.startsWith("127.0.0.1:");
  if (port) say(`Dashboard: http://${local ? address : `<address of this machine>:${port}`}`);
  if (first) {
    say(`Key: ${key ?? "KISKADEE_KEY in .env"}`);
    say("Keep a copy of the key. The ping URLs of your jobs depend on it.");
    say(`If this machine is on the internet, add HTTPS: ${DOCS}#https`);
  }
  if (/^\s*\[\[job\]\]/m.test(read("kiskadee.toml"))) {
    say("The page of each job shows the URL it must call.");
  }
}

async function finishDocker(folder) {
  const { KISKADEE_KEY: key, KISKADEE_ADDRESS: address, KISKADEE_FIRST: first, KISKADEE_SHOW_KEY: show } = process.env;
  if (first) await sendTest("http://127.0.0.1:8787", key);
  step("Done");
  sayServerDone({ first, address, key: show ? key : undefined });
  say(`After you edit kiskadee.toml or .env, run \`docker compose up -d --force-recreate\` in ${folder}.`);
}

async function finishNode(folder, key) {
  const unfinished = ".setup-unfinished";
  if (!fs.existsSync("data/kiskadee.db")) fs.writeFileSync(unfinished, "");
  const first = fs.existsSync(unfinished);
  const { service, installed } = findService(folder);
  const port = first ? await tryServer(key) : null;
  if (installed) {
    step("One step left");
    say(`Restart Kiskadee to use the changes: sudo systemctl restart ${service}`);
  } else if (fs.existsSync("/run/systemd/system")) {
    const file = path.join(folder, `${service}.service`);
    if (!fs.existsSync(file)) writeService(folder, file);
    step("One step left");
    say("To start Kiskadee now and after each restart of this machine, run:");
    say(`  sudo cp ${JSON.stringify(file)} /etc/systemd/system/`);
    say(`  sudo systemctl enable --now ${service}`);
    if (!first) say("If you already start it another way, restart it to use the changes.");
  } else {
    step("One step left");
    say(`${first ? "Start" : "Restart"} Kiskadee with \`npm start\` in ${folder} and keep it running.`);
  }
  if (!first) return;
  const host = process.env.HOST || parseEnv(read(".env")).HOST || "";
  say();
  sayServerDone({ first, address: `${host}:${port}`, key: terminal && process.stdout.isTTY ? key : undefined });
  say("After you edit kiskadee.toml or .env, restart Kiskadee.");
  fs.rmSync(unfinished, { force: true });
}

async function setUpServer(folder) {
  const secrets = loadSecrets();
  if (!fs.existsSync("kiskadee.toml")) await askConfig(secrets);
  await completeSecrets(secrets, null);
  if (target === "node") return finishNode(folder, secrets.KISKADEE_KEY);
  fs.chmodSync("kiskadee.toml", 0o644);
  fs.writeFileSync(path.join(temporary, "docker-folder"), folder);
}

async function run() {
  if (process.env.KISKADEE_FINISH) return finishDocker(process.env.KISKADEE_FINISH);
  const folder = enterFolder();
  step(`Setting up Kiskadee in ${folder}`);
  chooseTarget();
  await addFiles();
  if (target !== "cloudflare") return setUpServer(folder);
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
