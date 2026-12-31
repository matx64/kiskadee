<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="npm/assets/logo/kiskadee-logo-dark.svg">
    <img src="npm/assets/logo/kiskadee-logo.svg" alt="Kiskadee" height="64">
  </picture>
</h1>

Self-hosted uptime checks, pings and alerts.

Kiskadee tells you when a site goes down or a scheduled job doesn't run. We recommend running it on your own Cloudflare account. It's free for up to 40 sites, and it still alerts you when your server stops. You can also run it anywhere Docker or Node.js runs, such as a VPS, a home server or a Raspberry Pi.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/monitors-dark.png">
  <img src="docs/monitors.png" alt="The Monitors page: one site is down, the others are up">
</picture>

## Features

- **Sites:** a check every minute
- **Jobs:** an alert when a backup or cron job is late or fails
- **Domains:** a warning 30 and 7 days before one expires
- **Alerts:** Telegram, Discord, Slack, email or a webhook
- **Mute:** no alerts during maintenance
- **Dashboard:** uptime and past incidents, on your computer or phone
- **Status page:** public, if you want one

## Setup

| | Cloudflare (recommended) | Your own server |
| --- | --- | --- |
| Cost | Free for up to 40 sites | Your server |
| When your server stops | You still get alerts | Kiskadee stops too, so run it on a different machine from the one it checks |
| Sites inside your network | No | Yes |
| Updates and HTTPS | The script updates it, and HTTPS is included | You take care of both |

Both use the same `kiskadee.toml`, so you can change your mind later.

Choose one way:

**Script.** It asks where to run Kiskadee, what to monitor and where to send alerts, then starts it.

```sh
curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/setup.sh | bash
```

- **For Cloudflare,** you need a free [Cloudflare account](https://dash.cloudflare.com/sign-up) and [Node.js](https://nodejs.org) 22.19 or later.
- **For your own server,** run it on that server. You need [Docker](https://docs.docker.com/engine/install/) with Compose, or Node.js 24.15 or later, on a 64-bit x86 or ARM machine. See [Run on your own server](docs/setup.md#run-on-your-own-server) for HTTPS and updates.

**AI agent.** Paste this into an agent that can run commands on your computer or server.

```text
Set up Kiskadee for me. Follow https://raw.githubusercontent.com/matx64/kiskadee/main/docs/agent-setup.md
```

**Config file.** Write `kiskadee.toml` yourself, for [Cloudflare](docs/setup.md#set-up-with-a-config-file) or [your own server](docs/setup.md#set-up-your-server-with-a-config-file).

## Documentation

- [Setup](docs/setup.md): alert channels, your own server, custom domain, updating, removing
- [Reference](docs/reference.md): every key in `kiskadee.toml`, jobs, status page, API and limits
- [Development](AGENTS.md): code map, tests and releases

## License

[MIT](LICENSE)
