# How it works

Kiskadee is one Cloudflare Worker with a D1 database, and you deploy both to your own account. Every minute it requests each site, looks for late jobs, and sends the alerts that are due.

- A site is down after two failed checks in a row. You can change this with `failures`.
- You get one message when something goes down, a reminder every 6 hours, and one when it recovers.
- Kiskadee retries a message that couldn't be sent for up to 24 hours.
- The dashboard shows 30 days of uptime.

## Limits

Each run makes one request per site and one per message. The Cloudflare free plan allows 50 outgoing requests per run, and Kiskadee sends at most 8 messages in one, so the default limit is 40 sites. On a paid plan you can raise `max_sites`.

A run needs more CPU time than the 10 ms that the free plan gives a Worker. Kiskadee does its work in one Durable Object, which gets 30 seconds. The Worker only forwards requests to it.

Checks come from Cloudflare's network, and Kiskadee doesn't choose the location.
