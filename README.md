<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="npm/assets/logo/kiskadee-logo-dark.svg">
    <img src="npm/assets/logo/kiskadee-logo.svg" alt="Kiskadee" height="64">
  </picture>
</h1>

Self-hosted uptime checks, pings and alerts.

Kiskadee is an uptime and cron job monitor written in Rust. It runs on Cloudflare Workers, and up to 40 sites fit in the free plan. It alerts you on Telegram and by email when a site goes down or a job doesn't report.

It doesn't need a server, so it keeps working when yours stops.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/monitors-dark.png">
  <img src="docs/monitors.png" alt="The Monitors page: one site is down, the others are up">
</picture>

- **Sites.** Kiskadee requests each URL every minute and checks the status code and, if you set it, a piece of text. It alerts after two failed checks in a row.
- **Jobs.** Your backup or cron job calls a URL when it finishes. Kiskadee alerts when the call is late, when the job reports a failure, or when it starts and never finishes.
- **Alerts.** You get one message when something goes down, a reminder every 6 hours, and one when it recovers. Kiskadee retries a message that couldn't be sent for up to 24 hours.
- **Web pages.** A private dashboard shows the state, 30 days of uptime and past incidents. A public status page is optional.
- **Configuration.** Sites and jobs are in one TOML file in your own repository. A mistake in the file stops the deploy and the error says where it is.

## Setup

You need a Cloudflare account and Node.js. You don't need Rust.

1. Copy the [`example`](example) folder to your own repository and run `npm install` in it.

2. Create the database, then put the `database_id` it prints in `wrangler.toml`.

   ```sh
   npx wrangler d1 create kiskadee
   ```

3. Edit `kiskadee.toml` with your sites, jobs and channels.

4. Deploy, then add the secrets.

   ```sh
   npm run deploy
   export KISKADEE_KEY=$(openssl rand -hex 32)
   echo "$KISKADEE_KEY"
   echo "$KISKADEE_KEY" | npx wrangler secret put KISKADEE_KEY
   npx wrangler secret put TELEGRAM_BOT_TOKEN
   npx wrangler secret put RESEND_API_KEY
   ```

   Keep a copy of `KISKADEE_KEY`. It signs you in to the dashboard and protects the API, and the ping URLs are derived from it, so changing it changes them.

5. Open `https://kiskadee.<your-subdomain>.workers.dev`, sign in with the key, and send a test alert from the Alerts page.

Run `npm run deploy` again after each change to `kiskadee.toml`.

### Telegram

Create a bot with [@BotFather](https://t.me/BotFather) and use its token as `TELEGRAM_BOT_TOKEN`. Send the bot a message, then open `https://api.telegram.org/bot<token>/getUpdates` and copy `chat.id` to `chat_id`. For a channel, add the bot as an administrator and use `chat_id = "@channel"`.

### Email

Verify your domain in [Resend](https://resend.com) and create an API key with sending access. Use it as `RESEND_API_KEY`. The `from` address must be on that domain.

## Configuration

```toml
timezone = "America/Sao_Paulo"
remind_every = "6h"

[telegram]
chat_id = 123456789

[email]
from = "Kiskadee <alerts@example.com>"
to = ["you@example.com"]

[[site]]
id = "api"
name = "API"
url = "https://api.example.com/health"
contains = "ok"

[[job]]
id = "nightly-backup"
name = "Nightly backup"
cron = "0 3 * * *"
grace = "30m"
max_runtime = "1h"
```

You need at least one channel, and at least one site or job. Kiskadee stores the state of each site and job under its `id`, so a new `id` starts from zero. If you make a job run more often, give it a new `id`, or the time since its last report can count as late.

| Key | Default | Meaning |
| --- | --- | --- |
| `timezone` | `"UTC"` | Used for the times in messages and for `cron`. |
| `remind_every` | `"6h"` | How often to repeat an alert while something is down. Use `false` to turn reminders off. |
| `max_sites` | `40` | The deploy fails above this number of sites. See [Limits](#limits). |

Both `[[site]]` and `[[job]]` also accept `public = true`. See [Status page](#status-page).

### `[[site]]`

| Key | Default | Meaning |
| --- | --- | --- |
| `id` | required | Lowercase letters, digits, `-` and `_`. |
| `name` | the `id` | The name in messages. |
| `url` | required | Kiskadee doesn't follow redirects, so use the final URL. |
| `status` | any 2xx | A list of accepted status codes, such as `[200, 301]`. |
| `contains` | none | Text that must be in the first 1 MiB of the response. |
| `timeout` | `"10s"` | At most `"20s"`. |
| `failures` | `2` | How many checks in a row must fail before the alert. |

### `[[job]]`

| Key | Default | Meaning |
| --- | --- | --- |
| `id` | required | Lowercase letters, digits, `-` and `_`. |
| `name` | the `id` | The name in messages. |
| `every` or `cron` | required | How often the job runs, as a duration or a cron expression. |
| `timezone` | the top-level one | The time zone of `cron`. |
| `grace` | `"10m"` | How late a job can be before the alert. |
| `max_runtime` | none | How long a job can run after it reports a start. Until then it isn't late. |

## Report from a job

The page of each job in the dashboard shows its ping URL. The API also returns them:

```sh
curl -H "Authorization: Bearer $KISKADEE_KEY" https://kiskadee.<your-subdomain>.workers.dev/api/status
```

Then call it with `GET` or `POST`.

| URL | Meaning |
| --- | --- |
| `<ping_url>` | The job finished. |
| `<ping_url>/start` | The job started. Only needed with `max_runtime`. |
| `<ping_url>/fail` | The job failed. The first 250 characters of a `POST` body go in the alert. |
| `<ping_url>/<exit code>` | The job finished with `0`, or failed with any other code. |

```sh
./backup.sh
curl -fsS -m 10 --retry 3 "$PING_URL/$?"
```

Anyone with a ping URL can report for that job, so treat it as a secret. It gives no access to other jobs or to the API.

## Status page

The dashboard is private. To publish some of your monitors at `/status`, add the page and mark each one:

```toml
[status_page]
title = "Example status"

[[site]]
id = "website"
url = "https://example.com"
public = true
```

The page shows the name, the state and 30 days of uptime of each public monitor. It doesn't show URLs or failure reasons, and it can be up to a minute old. Without `[status_page]`, `/status` returns 404.

## API

Send the key as `Authorization: Bearer <KISKADEE_KEY>`.

| Request | Result |
| --- | --- |
| `GET /api/status` | The state of every monitor (`up`, `down` or `waiting`), and the ping URL of each job. |
| `POST /api/test` | Sends a test alert to every channel. |

## Monitor Kiskadee

`GET /health` returns 503 when checks haven't run for 5 minutes or when an alert has been waiting for 15 minutes. Point another monitor at it if you have one.

## Limits

Each run makes one request per site and one per message. The Cloudflare free plan allows 50 outgoing requests per run, and Kiskadee sends at most 8 messages in one, so the default limit is 40 sites. On a paid plan you can raise `max_sites`.

A run needs more CPU time than the 10 ms that the free plan gives a Worker. Kiskadee does its work in one Durable Object, which gets 30 seconds. The Worker only forwards requests to it.

Checks come from Cloudflare's network, and Kiskadee doesn't choose the location.

## Development

```sh
cargo install worker-build --version 0.9.0
cargo test -p kiskadee-core
./scripts/pack.sh
cd e2e && npm ci && npm test
```

`crates/core` has the configuration, schedule and alert rules. `crates/worker` has the Worker. `npm` is the package, with the Durable Object in `npm/index.js` and the styles and fonts in `npm/assets`. It is what `scripts/pack.sh` builds. To release, change the version in `Cargo.toml` and in the URL in `example/package.json`, run `scripts/pack.sh`, commit, and push a `v*` tag.

## Name

The great kiskadee is a loud yellow bird that sits in the open and calls its own name. The idea of naming the project after something that keeps watch came from "All Along the Watchtower", written by Bob Dylan and best known in the version by Jimi Hendrix.

## License

[MIT](LICENSE)
