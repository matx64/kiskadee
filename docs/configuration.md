# Configuration

Kiskadee reads `kiskadee.toml`. Run `npm run deploy` after each change. A mistake in the file stops the deploy, and the error says where it is.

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

You need at least one channel, and at least one site or job. Kiskadee stores the state of each site and job under its `id`, so a new `id` starts from zero. If you make a job run more often, give it a new `id`, or the time since its last report can count as late.

## General

These keys go at the top of the file, before the first `[section]`.

| Key | Default | Meaning |
| --- | --- | --- |
| `timezone` | `"UTC"` | Used for the times in messages and for `cron`. |
| `remind_every` | `"6h"` | How often to repeat an alert while something is down. Use `false` to turn reminders off. |
| `domains` | none | Domains to watch for expiry, as you registered them, without a subdomain. See [Domain expiry](how-it-works.md#domain-expiry). |
| `max_sites` | `40` | The deploy fails above this number of sites. See [Limits](how-it-works.md#limits). |

## Channels

| Key | Meaning |
| --- | --- |
| `[telegram]` `chat_id` | A number, or `"@channel"`. See [Telegram](setup.md#telegram). |
| `[email]` `from` | An address on a domain you verified in Resend, such as `"Kiskadee <alerts@example.com>"`. |
| `[email]` `to` | A list of addresses. |
| `[discord]` | No keys. See [Discord](setup.md#discord). |
| `[slack]` | No keys. See [Slack](setup.md#slack). |
| `[webhook]` | No keys. See [Webhook](setup.md#webhook). |

The secrets aren't in this file. See [Change the setup](setup.md#change-the-setup).

## Sites and jobs

Both `[[site]]` and `[[job]]` also accept `public = true`, which shows them on the status page. It needs a `[status_page]` section with an optional `title`, `"Status"` by default. See [Status page](status-page-and-api.md).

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
