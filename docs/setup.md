# Setup

You need a [Cloudflare account](https://dash.cloudflare.com/sign-up), [Node.js](https://nodejs.org) 22.19 or later, and at least one alert channel: [Telegram](#telegram), [email](#email), [Discord](#discord), [Slack](#slack) or a [webhook](#webhook). The script runs on macOS, Linux and WSL.

## Set up with the script

```sh
curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/setup.sh | bash
```

The script creates a `kiskadee` folder, signs you in to Cloudflare, asks for your channels, sites and jobs, deploys, and sends a test alert. It ends with the address of your dashboard and the key to sign in.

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

4. Run the script in the same folder. It asks nothing that the files already answer.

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

The domain must be on the same Cloudflare account. In `wrangler.toml`, replace `workers_dev = true` with these lines and deploy again:

```toml
workers_dev = false
routes = [{ pattern = "monitor.example.com", custom_domain = true }]
```

The ping URLs of your jobs change to the new address, so update your jobs too.

## Install the dashboard as an app

The dashboard can be an app on your phone or computer. Open it in the browser and choose **Install app** or **Add to Home screen** in the menu. On an iPhone or iPad, that option is in the share menu. The app needs a connection to show your monitors, and alerts still arrive through your channels.

## Sign in without a browser

On a server or in CI, set `CLOUDFLARE_API_TOKEN` instead of using `wrangler login`. Create the token in the [Cloudflare dashboard](https://dash.cloudflare.com/profile/api-tokens) from the "Edit Cloudflare Workers" template and add the D1 Edit permission.

If you have more than one Cloudflare account, also set `CLOUDFLARE_ACCOUNT_ID`.

## Script options

| Variable | Default | Meaning |
| --- | --- | --- |
| `KISKADEE_NAME` | `kiskadee` | The name of the Worker and the database. Use another name for a second install. |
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
