# Reference

- [Configuration](#configuration): every key in `kiskadee.toml`
- [Jobs](#jobs): how a job reports to Kiskadee
- [Alerts](#alerts): when Kiskadee sends one, and how to mute it
- [Domain expiry](#domain-expiry)
- [Status page](#status-page)
- [API](#api)
- [Limits](#limits)

## Configuration

Kiskadee reads `kiskadee.toml`. After each change, run `npm run deploy` on Cloudflare, or [restart it](setup.md#run-on-your-own-server) on your own server. A mistake in the file stops the deploy or the start, and the error says where it is.

```toml
timezone = "America/Sao_Paulo"
remind_every = "6h"
domains = ["example.com"]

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

You need at least one channel, and at least one site or job. The secrets of the channels aren't in this file. See [Change the setup](setup.md#change-the-setup).

These keys go at the top of the file, before the first `[section]`.

| Key | Default | Meaning |
| --- | --- | --- |
| `timezone` | `"UTC"` | Used for the times in messages and for `cron`. |
| `remind_every` | `"6h"` | How often to repeat an alert while something is down. Use `false` to turn reminders off. |
| `domains` | none | Domains to watch for expiry, as you registered them, without a subdomain. See [Domain expiry](#domain-expiry). |
| `max_sites` | `40` | Kiskadee refuses a file with more sites than this. See [Limits](#limits). |

### Channels

| Key | Meaning |
| --- | --- |
| `[telegram]` `chat_id` | A number, or `"@channel"`. See [Telegram](setup.md#telegram). |
| `[email]` `from` | An address on a domain you verified in Resend, such as `"Kiskadee <alerts@example.com>"`. |
| `[email]` `to` | A list of addresses. |
| `[discord]` | No keys. See [Discord](setup.md#discord). |
| `[slack]` | No keys. See [Slack](setup.md#slack). |
| `[webhook]` | No keys. See [Webhook](setup.md#webhook). |

### `[[site]]`

| Key | Default | Meaning |
| --- | --- | --- |
| `id` | required | Lowercase letters, digits, `-` and `_`. |
| `name` | the `id` | The name in messages. |
| `url` | required | Kiskadee doesn't follow redirects, so use the final URL. |
| `status` | any 2xx | A list of accepted status codes, such as `[200, 301]`. |
| `contains` | none | Text that must be in the first 1 MiB of the response. |
| `timeout` | `"10s"` | At most `"20s"`. A slower site counts as failed. |
| `failures` | `2` | How many checks in a row must fail before the alert. |
| `successes` | `2` | How many checks in a row must pass before the site is up again. |
| `headers` | none | Headers to send with each check. See [Request headers](#request-headers). |
| `public` | `false` | Shows it on the [status page](#status-page). |

#### Request headers

Use `headers` for a page that needs a token:

```toml
[[site]]
id = "api"
url = "https://api.example.com/health"
headers = { Authorization = "Bearer ${API_TOKEN}" }
```

Kiskadee replaces `${API_TOKEN}` with the secret of that name, so the token stays out of this file. Choose any name in capitals, put its value in `.env`, and run the setup script again, or restart Kiskadee on your own server. See [Change the setup](setup.md#change-the-setup). Without the secret, the check fails and the alert names what is missing.

You can write a value that isn't secret as it is. Everyone who can read `kiskadee.toml` can read it. The `Host` header can't be changed, and `${KISKADEE_KEY}` isn't allowed because it opens your dashboard.

### `[[job]]`

| Key | Default | Meaning |
| --- | --- | --- |
| `id` | required | Lowercase letters, digits, `-` and `_`. |
| `name` | the `id` | The name in messages. |
| `every` or `cron` | required | How often the job runs, as a duration or a cron expression. |
| `timezone` | the top-level one | The time zone of `cron`. |
| `grace` | `"10m"` | How late a job can be before the alert. |
| `max_runtime` | none | How long a job can run after it reports a start. Until then it isn't late. |
| `public` | `false` | Shows it on the [status page](#status-page). |

Kiskadee stores the state of each site and job under its `id`, so a new `id` starts from zero. If you make a job run more often, give it a new `id`, or the time since its last report can count as late.

## Jobs

Each job has its own ping URL, and your job calls it when it finishes. Kiskadee alerts when the call is late, when the job reports a failure, or when it starts and never finishes. The page of each job in the dashboard shows its ping URL.

Call the URL with `GET` or `POST`.

| URL | Meaning |
| --- | --- |
| `<ping_url>` | The job finished. |
| `<ping_url>/start` | The job started. Only needed with `max_runtime`. |
| `<ping_url>/fail` | The job failed. |
| `<ping_url>/<exit code>` | The job finished with `0`, or failed with any other code. |

When a job fails, the first 250 characters of a `POST` body go in the alert. This script reports the exit code of a backup:

```sh
./backup.sh
curl -fsS -m 10 --retry 3 --retry-connrefused "$PING_URL/$?"
```

Anyone with a ping URL can report for that job, so treat it as a secret. It gives no access to other jobs or to the API.

## Alerts

You get one message when something goes down, a reminder every 6 hours, and one when it recovers. Kiskadee retries a message that couldn't be sent for up to 24 hours, and the Alerts page shows why it failed.

### Mute alerts

Mute one monitor on its page, or all of them on the Monitors page, for up to 30 days. The [API](#api) can do it too. Checks continue, and the dashboard and the status page still show what is down.

- A problem that starts and ends during the mute sends nothing. It stays in the list of incidents.
- If something is still down when the mute ends, you get the alert then. If you end the mute yourself and you already had an alert for that problem, only the usual reminders follow.
- If you already had an alert, you get the recovery message even during the mute.
- When you mute all monitors, one that already has a longer mute keeps it.

## Domain expiry

Kiskadee reads the expiry date of each domain in `domains` once a day, from the public data of its registry (RDAP). It alerts 30 days before, 7 days before, and when the domain has expired. If your registrar renews the domain automatically, the alerts stop once the registry has the new date. A mute doesn't affect them.

Act on the 7-day alert. Many registries, including those of `.com` and `.net`, extend a domain by a year on its expiry date, before your registrar confirms the payment. For those, the date can look fine and the last alert never comes.

Some registries don't publish this data, such as those of `.io`, `.co`, `.me`, `.de` and `.eu`. The Monitors page shows an error for those domains. If Kiskadee can't read a date for 3 days, it also sends you one alert, and keeps warning you from the last date it read.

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

The `title` is optional, and `"Status"` by default. Kiskadee refuses the file if the section is there and no monitor is public, or the other way around.

The page shows the name, the state and 30 days of uptime of each public monitor. It doesn't show URLs or failure reasons, and it can be up to a minute old. Without `[status_page]`, `/status` returns 404.

## API

Send the key as `Authorization: Bearer <KISKADEE_KEY>`.

| Request | Result |
| --- | --- |
| `GET /api/status` | The state of every monitor (`up`, `down` or `waiting`), when its mute ends, and the ping URL of each job. Also the expiry date of each domain, the time of the last run, and the alerts that weren't delivered yet. |
| `POST /api/test` | Sends a test alert to every channel. |
| `POST /api/mute?for=30m` | Mutes every monitor. Add `&monitor=<id>` to mute only one. |
| `POST /api/unmute` | Ends the mute. It also accepts `?monitor=<id>`. |

Times are Unix seconds, and `muted_until` is `null` when a monitor isn't muted. This mutes the site `api` for 10 minutes, for example before a deploy:

```sh
curl -fsS -X POST -H "Authorization: Bearer $KISKADEE_KEY" "https://<your dashboard>/api/mute?monitor=api&for=10m"
```

`GET /health` needs no key. It returns 503 when checks haven't run for 5 minutes or when an alert has been waiting for 15 minutes. Point another monitor at it if you have one.

## Limits

### On Cloudflare

Kiskadee is one Cloudflare Worker with a D1 database. Each run makes one request per site, one per message, and then at least two when it looks up a domain. The Cloudflare free plan allows 50 outgoing requests per run, and Kiskadee sends at most 8 messages in one run, so the default limit is 40 sites. On a paid plan you can raise `max_sites`.

A run needs more CPU time than the 10 ms that the free plan gives a Worker. Kiskadee does its work in one Durable Object, which gets 30 seconds. The Worker only forwards requests to it.

Checks come from Cloudflare's network, and Kiskadee doesn't choose the location. It can't check sites inside your own network.

### On your own server

Kiskadee is one Node.js process with an SQLite file. The limits of Cloudflare don't apply, so raise `max_sites` if you have more than 40 sites. Kiskadee checks 6 sites at a time, so many slow sites can make a run longer than a minute. The next run then waits for the following minute.

Checks come from your server, so they can reach sites inside your network. Run only one Kiskadee for each data folder. A second one refuses to start.
