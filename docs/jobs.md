# Jobs

Add each job to `kiskadee.toml` as a [`[[job]]`](configuration.md#job). Each one has its own ping URL, and your job calls it when it finishes. Kiskadee alerts when the call is late, when the job reports a failure, or when it starts and never finishes.

## Find the ping URL

The page of each job in the dashboard shows its ping URL. The API also returns them:

```sh
curl -H "Authorization: Bearer $KISKADEE_KEY" https://<your dashboard>/api/status
```

## Report

Call the URL with `GET` or `POST`.

| URL | Meaning |
| --- | --- |
| `<ping_url>` | The job finished. |
| `<ping_url>/start` | The job started. Only needed with `max_runtime`. |
| `<ping_url>/fail` | The job failed. The first 250 characters of a `POST` body go in the alert. |
| `<ping_url>/<exit code>` | The job finished with `0`, or failed with any other code. |

This script reports the exit code of a backup:

```sh
./backup.sh
curl -fsS -m 10 --retry 3 "$PING_URL/$?"
```

Anyone with a ping URL can report for that job, so treat it as a secret. It gives no access to other jobs or to the API.
