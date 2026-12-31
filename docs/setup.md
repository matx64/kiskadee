# Setup

Kiskadee runs on Cloudflare or on your own server. We recommend Cloudflare, because it's free and it still alerts you when your server stops. For the other way, go to [Run on your own server](#run-on-your-own-server). The rest of this page is about Cloudflare, except the sections about alert channels, which are the same for both.

For Cloudflare, you need a [Cloudflare account](https://dash.cloudflare.com/sign-up), [Node.js](https://nodejs.org) 22.19 or later, and at least one alert channel: [Telegram](#telegram), [email](#email), [Discord](#discord), [Slack](#slack) or a [webhook](#webhook). The script runs on macOS, Linux and WSL.

## Set up with the script

```sh
curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/setup.sh | bash
```

The script asks where to run Kiskadee. Choose Cloudflare. It creates a `kiskadee` folder, signs you in to Cloudflare, asks for your channels, sites and jobs, deploys, and sends a test alert. It ends with the address of your dashboard and the key to sign in.

If it stops halfway, fix what it reports and run it again. It keeps the files it already wrote, and it doesn't replace a Worker or a database that another folder created.

The folder holds your whole setup:

| File | Contents |
| --- | --- |
| `kiskadee.toml` | Sites, jobs, domains and channels. |
| `wrangler.toml` | The Cloudflare settings, with the ID of your database. |
| `.env` | The secrets. Git ignores it. |
| `package.json`, `worker.js` | The Kiskadee version and the entry point. |

You can keep the folder in a private Git repository. Store a copy of `KISKADEE_KEY` somewhere else, such as a password manager.

## Set up with a config file

1. Get the files.

   ```sh
   mkdir kiskadee && cd kiskadee
   curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/example.tar.gz | tar -xz
   cp .env.example .env
   ```

2. Edit `kiskadee.toml`. See [Configuration](reference.md#configuration).

3. Put the secret of each channel you use in `.env`. The sections below say how to get it. Add any secret you use in [request headers](reference.md#request-headers) too. Leave `KISKADEE_KEY` empty and the script generates it.

4. Run the script in the same folder and choose Cloudflare. It asks nothing that the files already answer.

   ```sh
   curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/setup.sh | bash
   ```

### Without the script

Replace step 4 with these commands. Before the last one, put the `database_id` that `d1 create` prints in `wrangler.toml`, and the key that `openssl` prints in `.env` as `KISKADEE_KEY`.

```sh
npm install
npx wrangler login
npx wrangler d1 create kiskadee
openssl rand -hex 32
npm run deploy -- --secrets-file .env
```

Open the address that the deploy prints, sign in with the key, and send a test alert from the Alerts page.

## Change the setup

After you edit `kiskadee.toml`, deploy it:

```sh
npm run deploy
```

To add or change a channel, or a secret used in [request headers](reference.md#request-headers), edit `kiskadee.toml` and `.env`, then run the setup script again in the folder. After that, send a test alert from the Alerts page.

The script never replaces a `KISKADEE_KEY` that is already deployed, because a new key signs you out and changes the ping URL of every job. To change it, run `npx wrangler secret put KISKADEE_KEY` and put the same value in `.env`.

## Telegram

1. Create a bot with [@BotFather](https://t.me/BotFather) and copy its token. This is `TELEGRAM_BOT_TOKEN`.
2. Send any message to your bot.
3. The script finds the chat ID. To find it yourself, open `https://api.telegram.org/bot<token>/getUpdates` and copy `chat.id` to `chat_id` in `kiskadee.toml`.

For a channel, add the bot as an administrator and use `chat_id = "@channel"`.

## Email

1. Verify your domain in [Resend](https://resend.com).
2. Create an API key with sending access. This is `RESEND_API_KEY`.
3. Set `from` in `kiskadee.toml` to an address on that domain.

## Discord

1. In the settings of the channel, open Integrations > Webhooks, create a webhook and copy its URL. This is `DISCORD_WEBHOOK_URL`.
2. Add a line with `[discord]` at the end of `kiskadee.toml`.

## Slack

1. Create an app with an [incoming webhook](https://api.slack.com/messaging/webhooks) for the channel and copy its URL. This is `SLACK_WEBHOOK_URL`.
2. Add a line with `[slack]` at the end of `kiskadee.toml`.

## Webhook

Use this for any other service that accepts JSON over HTTP. Put its address in `WEBHOOK_URL`, and add a line with `[webhook]` at the end of `kiskadee.toml`. Kiskadee sends each alert as a `POST` request:

```json
{ "title": "🔴 API is down", "message": "🔴 API is down\nReason: returned 503\nSince: 22 Dec 2026, 16:52 UTC\nhttps://api.example.com/health" }
```

Any 2xx answer means the alert arrived. After any other answer Kiskadee sends it again, for up to 24 hours. Each attempt has the same `Idempotency-Key` header, so you can ignore repeats.

These services work without anything in between. Use this as the address:

- **[ntfy](https://docs.ntfy.sh/install/) on your own server:** `https://<your server>/<topic>?template=yes&title={{.title}}&message={{.message}}`. Avoid the free plan of ntfy.sh. It limits messages by IP address, and Cloudflare Workers share their addresses, so it can [refuse your alerts](https://github.com/binwiederhier/ntfy/issues/1963).
- **[Gotify](https://gotify.net):** `https://<your server>/message?token=<app token>`. Set the default priority of the app in Gotify to 4 or more, or your phone stays silent.

## Custom domain

This is for Cloudflare. For your own server, see [HTTPS](#https).

The domain must be on the same Cloudflare account. In `wrangler.toml`, replace `workers_dev = true` with these lines and deploy again:

```toml
workers_dev = false
routes = [{ pattern = "monitor.example.com", custom_domain = true }]
```

The ping URLs of your jobs change to the new address, so update your jobs too.

## Install the dashboard as an app

The dashboard can be an app on your phone or computer. Open it in the browser and choose **Install app** or **Add to Home screen** in the menu. On an iPhone or iPad, that option is in the share menu. The dashboard needs HTTPS for this. The app needs a connection to show your monitors, and alerts still arrive through your channels.

## Sign in without a browser

On a server or in CI, set `CLOUDFLARE_API_TOKEN` instead of using `wrangler login`. Create the token in the [Cloudflare dashboard](https://dash.cloudflare.com/profile/api-tokens) from the "Edit Cloudflare Workers" template and add the D1 Edit permission.

If you have more than one Cloudflare account, also set `CLOUDFLARE_ACCOUNT_ID`.

## Script options

| Variable | Default | Meaning |
| --- | --- | --- |
| `KISKADEE_TARGET` | asks | Where to run Kiskadee: `cloudflare`, `docker` or `node`. When the script can't ask, a new folder uses `cloudflare`, but a folder with the files of the example needs this variable. |
| `KISKADEE_NAME` | `kiskadee` | The name of the Worker and the database on Cloudflare. Use another name for a second install. |
| `KISKADEE_NONINTERACTIVE` | unset | Set it to `1` to never ask a question. The script stops if something is missing, and it doesn't print the key. |
| `KISKADEE_VERSION` | the latest release in a new folder | The version to install, such as `0.2.1` or `latest`. In a folder that has another version, the script changes to this one without asking. |

Set them for `bash`, not for `curl`. To use another folder, pass its path:

```sh
curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/setup.sh | KISKADEE_NAME=kiskadee-2 bash -s -- my-folder
```

## Update

Run the setup script again in the folder. When there is a [newer release](https://github.com/matx64/kiskadee/releases/latest), it asks if you want to update, then deploys. Your configuration, key and history stay.

```sh
curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/setup.sh | bash
```

Where the script can't ask, such as in CI, choose the version yourself:

```sh
curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/setup.sh | KISKADEE_NONINTERACTIVE=1 KISKADEE_VERSION=latest bash
```

The script writes the new version to `package.json`. If you keep the folder in Git, commit that file and `package-lock.json`. Without the script, change both version numbers in the `kiskadee` URL in `package.json`, then run `npm install` and `npm run deploy`.

## Remove

These commands delete the Worker, the database and all history. Use your own name if you changed it.

```sh
npx wrangler delete
npx wrangler d1 delete kiskadee
```

## Run on your own server

Kiskadee also runs on any 64-bit x86 or ARM machine, such as a VPS, a home server or a Raspberry Pi with a 64-bit system. It keeps its data in one SQLite file and needs no other service.

Run it on a different machine from the ones it checks. If its own machine or network stops, it can't alert you. To cover that, have another monitor request `/health`, as described in the [API](reference.md#api).

### Set up your server with the script

You need [Docker](https://docs.docker.com/engine/install/) with Compose, or [Node.js](https://nodejs.org) 24.15 or later. Run this on the server and choose Docker or Node.js:

```sh
curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/setup.sh | bash
```

The script creates a `kiskadee` folder, asks for your channels, sites and jobs, and sends a test alert. It ends with the address of your dashboard and the key to sign in.

With Docker, Kiskadee is then running. With Node.js on Linux, the script writes a systemd service and shows the two commands that start it. They need `sudo`, so the script doesn't run them.

After you add a channel to `kiskadee.toml`, run the script again in the folder. It asks for the missing secret.

### Set up your server with a config file

#### With Docker

1. Get the files and create the key.

   ```sh
   mkdir kiskadee && cd kiskadee
   curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/example.tar.gz | tar -xz
   (umask 077 && sed "s/^KISKADEE_KEY=.*/KISKADEE_KEY=$(openssl rand -hex 32)/" .env.example > .env)
   ```

2. Edit `kiskadee.toml`. See [Configuration](reference.md#configuration).

3. Put the secret of each channel you use in `.env`. The sections from [Telegram](#telegram) to [Webhook](#webhook) say how to get it. If a value has a `$`, put it in single quotes.

4. Start it.

   ```sh
   docker compose up -d
   ```

5. Open `http://<your server>:8787`, sign in with the `KISKADEE_KEY` from `.env`, and send a test alert from the Alerts page.

If the page doesn't open, `docker compose logs` says why. Delete `wrangler.toml`, `worker.js` and `package.json`. Only Cloudflare and the setup without Docker use them, and without them the setup script knows that this folder uses Docker.

Inside the container, `localhost` is the container itself. To check a site on the same machine, use the address of that machine in `url`.

To change something, edit `kiskadee.toml` or `.env`, then run:

```sh
docker compose up -d --force-recreate
```

#### Without Docker

You need [Node.js](https://nodejs.org) 24.15 or later. Follow steps 1 to 3 above, then run:

```sh
npm install --omit=dev
npm start
```

Kiskadee stores its data in the `data` folder next to `kiskadee.toml`. Restart it after each change. To keep it running on Linux, save this as `/etc/systemd/system/kiskadee.service`, with your own user, folder and path of `node`:

```ini
[Unit]
Description=Kiskadee
Wants=network-online.target
After=network-online.target

[Service]
User=you
WorkingDirectory=/home/you/kiskadee
ExecStart=/usr/bin/node node_modules/kiskadee/server.js
Restart=always
RestartSec=5

[Install]
WantedBy=multi-user.target
```

Then run `sudo systemctl enable --now kiskadee`.

### HTTPS

Without HTTPS, anyone on the network path can read your key when you sign in. That can be fine on a home network. On the internet, put Kiskadee behind a reverse proxy that adds HTTPS, such as [Caddy](https://caddyserver.com):

```text
monitor.example.com {
  reverse_proxy 127.0.0.1:8787
}
```

Then close the direct port. With Docker, change the port in `compose.yaml` to `"127.0.0.1:8787:8787"`. Docker opens ports past most firewalls, so a firewall rule isn't enough. Without Docker, add `HOST=127.0.0.1` to `.env`.

Kiskadee reads its own address from the `Host` and `X-Forwarded-Proto` headers and uses it in the ping URLs. Caddy sends both. In nginx, add `proxy_set_header Host $host;` and `proxy_set_header X-Forwarded-Proto $scheme;`.

### Settings

These go in `.env`. With Docker, change the port in `compose.yaml` instead.

| Variable | Default | Meaning |
| --- | --- | --- |
| `PORT` | `8787` | The port of the dashboard and the pings. |
| `HOST` | every address | The address to listen on. |

### Update, back up and remove

| | With Docker | Without Docker |
| --- | --- | --- |
| Update | `docker compose pull && docker compose up -d` | Change both version numbers in the `kiskadee` URL in `package.json`, run `npm install --omit=dev`, and restart |
| Back up | `docker compose stop`, then `docker compose cp kiskadee:/kiskadee/data backup`, then `docker compose start` | Stop Kiskadee and copy the `data` folder |
| Remove, with all history | `docker compose down -v` | Stop Kiskadee and delete the folder |

To update, you can also run the setup script again in the folder. With Node.js, restart Kiskadee after it.

Keep a copy of `kiskadee.toml` and `.env` too. The ping URLs of your jobs depend on `KISKADEE_KEY`.

### Move between Cloudflare and your own server

Copy `kiskadee.toml` and `.env` to a new folder and run the setup script there. Keep the same `KISKADEE_KEY`. The history doesn't move. The address in the ping URLs changes, so update your jobs. Remove the old install once the new one works, or you get every alert twice.
