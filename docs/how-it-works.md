# How it works

Kiskadee is one Cloudflare Worker with a D1 database, and you deploy both to your own account. Every minute it requests each site, looks for late jobs, and sends the alerts that are due.

- A site is down after two failed checks in a row. You can change this with `failures`.
- You get one message when something goes down, a reminder every 6 hours, and one when it recovers.
- Kiskadee retries a message that couldn't be sent for up to 24 hours.
- The dashboard shows 30 days of uptime.

## Mute alerts

Mute one monitor on its page, or all of them on the Monitors page, for up to 30 days. The [API](status-page-and-api.md#api) can do it too. Checks continue, and the dashboard and the status page still show what is down.

- A problem that starts and ends during the mute sends nothing. It stays in the list of incidents.
- If something is still down when the mute ends, you get the alert then. If you end the mute yourself and you already had an alert for that problem, only the usual reminders follow.
- If you already had an alert, you get the recovery message even during the mute.
- When you mute all monitors, one that already has a longer mute keeps it.

## Domain expiry

Kiskadee reads the expiry date of each domain in `domains` once a day, from the public data of its registry (RDAP). It alerts 30 days before, 7 days before, and when the domain has expired. If your registrar renews the domain automatically, the alerts stop once the registry has the new date. A mute doesn't affect them.

Act on the 7-day alert. Many registries, including those of `.com` and `.net`, extend a domain by a year on its expiry date, before your registrar confirms the payment. For those, the date can look fine and the last alert never comes.

Some registries don't publish this data, such as those of `.io`, `.co`, `.me`, `.de` and `.eu`. The Monitors page shows an error for those domains. If Kiskadee can't read a date for 3 days, it also sends you one alert, and keeps warning you from the last date it read.

## Limits

Each run makes one request per site, one per message, and then at least two when it looks up a domain. The Cloudflare free plan allows 50 outgoing requests per run, and Kiskadee sends at most 8 messages in one run, so the default limit is 40 sites. On a paid plan you can raise `max_sites`.

A run needs more CPU time than the 10 ms that the free plan gives a Worker. Kiskadee does its work in one Durable Object, which gets 30 seconds. The Worker only forwards requests to it.

Checks come from Cloudflare's network, and Kiskadee doesn't choose the location.
