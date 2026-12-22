<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="npm/assets/logo/kiskadee-logo-dark.svg">
    <img src="npm/assets/logo/kiskadee-logo.svg" alt="Kiskadee" height="64">
  </picture>
</h1>

Self-hosted uptime checks, pings and alerts.

Kiskadee tells you on Telegram, Discord, Slack or by email when a site goes down or a scheduled job doesn't run. It is for people who look after a few sites, servers or side projects and don't want to pay for a monitoring service or keep a server just for it.

It runs on your own Cloudflare account, and the free plan covers up to 40 sites. Because it isn't on your server, it still alerts you when your server stops.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/monitors-dark.png">
  <img src="docs/monitors.png" alt="The Monitors page: one site is down, the others are up">
</picture>

- **Sites.** Kiskadee requests each URL every minute and alerts after two failed checks in a row.
- **Jobs.** Your backup or cron job calls a URL when it finishes. You get an alert if the call is late or reports a failure.
- **Domains.** You get an alert 30 and 7 days before a domain expires.
- **Alerts.** You get one message when something goes down, a reminder every 6 hours, and one when it recovers. You can mute them during maintenance.
- **Web pages.** A private dashboard shows uptime and past incidents. You can install it on your phone. You can also publish a status page.

## Setup

You need a free [Cloudflare account](https://dash.cloudflare.com/sign-up), [Node.js](https://nodejs.org) 22.19 or later, and somewhere to get alerts: Telegram, Discord, Slack, a webhook, or email through [Resend](https://resend.com). Choose one way:

**Script.** It asks what to monitor and where to send alerts, then deploys.

```sh
curl -fsSL https://github.com/matx64/kiskadee/releases/latest/download/setup.sh | bash
```

**Config file.** Write `kiskadee.toml` yourself, then deploy it. See [Set up with a config file](docs/setup.md#set-up-with-a-config-file).

**AI agent.** Paste this into an agent that can run commands on your computer:

```text
Set up Kiskadee for me. Follow https://raw.githubusercontent.com/matx64/kiskadee/main/docs/agent-setup.md
```

## Documentation

- [Setup](docs/setup.md): alert channels, custom domain, updating, removing
- [Configuration](docs/configuration.md): every key in `kiskadee.toml`
- [Jobs](docs/jobs.md): how a job reports to Kiskadee
- [Status page and API](docs/status-page-and-api.md)
- [How it works](docs/how-it-works.md): where it runs, and its limits
- [Contributing](CONTRIBUTING.md)

## License

[MIT](LICENSE)
