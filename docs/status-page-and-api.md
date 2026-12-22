# Status page and API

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
