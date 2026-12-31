# Set up Kiskadee with an AI agent

These instructions are for the agent. If you are a person, see [Setup](setup.md).

Kiskadee is an uptime and cron job monitor that runs on the user's own Cloudflare account or server. Your task is to write its configuration, let the user add the secrets, deploy it, and check that it works.

## Rules

- Never ask for a token or key in the chat, and never print `.env` or a secret. The user types them into `.env`.
- Don't delete or replace an existing Worker or D1 database. If the script says one exists, tell the user and ask what to do.
- Don't change the jobs or servers of the user unless they ask.

## 1. Check the computer

Use Cloudflare unless the user asked for their own server or doesn't want a Cloudflare account. It's free and still sends alerts when their server stops.

- **Cloudflare:** `node --version` must be 22.19 or later. The script needs macOS, Linux or WSL.
- **Own server:** `docker compose version` must work on the server, which must be a 64-bit x86 or ARM machine. Do every step below on that server. Tell the user that Kiskadee can't alert them when that server itself stops.

If the user already has a folder with a `kiskadee.toml`, work there. Otherwise create a `kiskadee` folder where they want it.

## 2. Ask what to monitor

Ask in one message:

- Which site URLs to check, and whether any of them needs a token or another header.
- Which scheduled jobs to watch, and how often each one runs.
- Whether alerts go to Telegram, email, Discord, Slack or another service by webhook. They can choose more than one. For email, ask for the sender, which must be on a domain verified in [Resend](https://resend.com), and the recipient.
- Which domains to watch for expiry. Suggest the registered domains of their sites, such as `example.com` for `api.example.com`.
- Their time zone, if you can't read it from the computer.

Request each URL. Kiskadee doesn't follow redirects and expects a 2xx status, so use the final URL. Tell the user about any URL that fails.

```sh
curl -s -o /dev/null -w '%{http_code} %{redirect_url}\n' <url>
```

## 3. Write the files

Write `kiskadee.toml`. Leave out the channels and jobs the user doesn't want. Discord, Slack and webhook channels are a section without keys: `[discord]`, `[slack]` or `[webhook]`. Every key is in [reference.md](https://raw.githubusercontent.com/matx64/kiskadee/main/docs/reference.md).

```toml
timezone = "America/Sao_Paulo"
domains = ["example.com"]

[telegram]
chat_id = 123456789

[email]
from = "Kiskadee <alerts@example.com>"
to = ["you@example.com"]

[[site]]
id = "website"
name = "Website"
url = "https://example.com"

[[job]]
id = "nightly-backup"
name = "Nightly backup"
cron = "0 3 * * *"
```

If `.env` doesn't exist, create it with mode 600 and one empty line for `KISKADEE_KEY` and for each channel the user chose: `TELEGRAM_BOT_TOKEN`, `RESEND_API_KEY`, `DISCORD_WEBHOOK_URL`, `SLACK_WEBHOOK_URL` or `WEBHOOK_URL`. For Telegram and email:

```sh
(umask 077 && printf 'TELEGRAM_BOT_TOKEN=\nRESEND_API_KEY=\nKISKADEE_KEY=\n' > .env)
```

For a site that needs a token, write `headers = { Authorization = "Bearer ${API_TOKEN}" }` in its `[[site]]` and add an empty line for `API_TOKEN` to `.env`. The user fills it in. Any name in capitals works.

Leave `KISKADEE_KEY` empty. Step 6 fills it in.

## 4. Ask the user for their part

Give the user the full path of `.env` and ask them to do this, then wait:

- **Telegram:** create a bot with [@BotFather](https://t.me/BotFather), put its token in `TELEGRAM_BOT_TOKEN`, and send the bot any message.
- **Email:** create an API key with sending access in Resend and put it in `RESEND_API_KEY`.
- **Discord:** in the settings of the channel, open Integrations > Webhooks, create one and put its URL in `DISCORD_WEBHOOK_URL`.
- **Slack:** create an [incoming webhook](https://api.slack.com/messaging/webhooks) and put its URL in `SLACK_WEBHOOK_URL`.
- **Webhook:** put the address in `WEBHOOK_URL`. Kiskadee posts `{"title": "...", "message": "..."}` to it. For Gotify or ntfy, see [Webhook](https://raw.githubusercontent.com/matx64/kiskadee/main/docs/setup.md).

For Telegram, read the chat ID without printing the token, confirm the name with the user, and put the ID in `kiskadee.toml`:

```sh
node --env-file=.env -e 'fetch(`https://api.telegram.org/bot${process.env.TELEGRAM_BOT_TOKEN}/getUpdates`).then((r) => r.json()).then((r) => console.log(r.ok ? r.result.map((u) => (u.message ?? u.channel_post)?.chat).filter(Boolean) : r.description))'
```

On a server without Node.js, replace `node --env-file=.env` with `docker run --rm --env-file .env node:24-slim node`. An empty list means the bot has no recent message. Ask the user to send another one.

## 5. Sign in to Cloudflare

Skip this step on the user's own server.

Run `npx --yes wrangler whoami`. If the user isn't signed in, run `npx --yes wrangler login`. It opens a browser and waits for the user to approve. If there is no browser on this computer, see [Sign in without a browser](https://github.com/matx64/kiskadee/blob/main/docs/setup.md#sign-in-without-a-browser).

If the script later lists more than one account, ask the user which one to use and set `CLOUDFLARE_ACCOUNT_ID`.

## 6. Deploy

### Cloudflare

In the folder with `kiskadee.toml`:

```sh
curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/setup.sh | KISKADEE_NONINTERACTIVE=1 bash
```

It downloads the other files, creates the database, deploys and sends a test alert. Allow it 10 minutes. When something is missing or fails it says what, and you can run it again after you fix it.

### Own server

In the folder with `kiskadee.toml`, download `compose.yaml`, fill in the key if it's empty, and start Kiskadee:

```sh
curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/example.tar.gz | tar -xz compose.yaml
sed -i "s/^KISKADEE_KEY=$/KISKADEE_KEY=$(openssl rand -hex 32)/" .env
docker compose up -d
```

The dashboard URL is `http://<server>:8787`. If it doesn't answer, read `docker compose logs`. Then send the test alert in the next step. If the server is on the internet, tell the user to add HTTPS and close the port, and link to [HTTPS](https://github.com/matx64/kiskadee/blob/main/docs/setup.md#https).

## 7. Check it

- Ask the user if the test alert arrived. On the user's own server, or if the script couldn't send it, send one with this command:

  ```sh
  KISKADEE_URL=<dashboard URL> node --env-file=.env -e 'fetch(`${process.env.KISKADEE_URL}/api/test`, { method: "POST", headers: { authorization: `Bearer ${process.env.KISKADEE_KEY}` } }).then((r) => r.text()).then(console.log)'
  ```

  On a server with Docker, replace the start of the command, up to `-e`, with `docker compose exec -e KISKADEE_URL=http://localhost:8787 kiskadee node`. The same goes for the command below.

- Request `<dashboard URL>/health`. It returns 503 with `Waiting for the first run` until Cloudflare starts the schedule, which can take 15 minutes. On the user's own server it takes seconds. After that it returns 200.
- Read the state of each monitor without printing the key. A site that is `down` needs a look before you finish.

  ```sh
  KISKADEE_URL=<dashboard URL> node --env-file=.env -e 'fetch(`${process.env.KISKADEE_URL}/api/status`, { headers: { authorization: `Bearer ${process.env.KISKADEE_KEY}` } }).then((r) => r.json()).then((r) => r.monitors.forEach((m) => console.log(m.id, m.state, m.reason ?? "")))'
  ```

## 8. Report to the user

- The dashboard URL. They sign in with `KISKADEE_KEY` from `.env` and should keep a copy of it in a password manager.
- What you monitor, and anything that is down or that you couldn't check.
- For each job, that its page in the dashboard shows the URL it must call. See [Jobs](https://github.com/matx64/kiskadee/blob/main/docs/reference.md#jobs). Until the job calls it, Kiskadee can't confirm that it runs.
- To change something later: edit `kiskadee.toml` and run `npm run deploy` in the folder. To add a channel or a secret for a header, also put the secret in `.env` and run the setup script again instead. On their own server, edit either file and run `docker compose up -d --force-recreate`.
