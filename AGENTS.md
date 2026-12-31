# Kiskadee

Kiskadee checks sites every minute, waits for pings from scheduled jobs, watches domain expiry, and sends alerts. It is a Rust Worker with a D1 database. Each user deploys it to their own Cloudflare account, which we recommend, or runs the same Worker on their own server with Node.js and SQLite. There is no hosted service.

What matters most, in order:

1. **An alert is never lost and never repeated by mistake.** A failure that Kiskadee can't act on must show up in an alert, on the dashboard or in `/health`.
2. **It fits the Cloudflare free plan.** That is 50 outgoing requests in each run.
3. **It stays small.** Prefer a better default to a new setting, and a webhook to a new channel.

## Code map

- `crates/core`: the rules, with no Cloudflare code. `config.rs` parses `kiskadee.toml`, `status.rs` decides when to alert, `schedule.rs` when a job is late, `domain.rs` when to warn about a domain.
- `crates/worker`: the Worker. `run.rs` is the run of each minute, `store.rs` has all the SQL, `routes.rs` the API and pings, `pages.rs` and `views.rs` the dashboard.
- `npm`: the package users install. `index.js` has the Durable Object, `node.js` and `server.js` run the Worker on the user's own server, `migrations` the D1 schema, `assets` the styles and fonts. `npm/build` is generated.
- `example`: the files of a new install, on Cloudflare or on a server.
- `Dockerfile`: the image of the server, with the files of `npm`.
- `setup.sh`: the setup and update script for Cloudflare and servers, a Node.js program inside a shell script. Without Node.js, it asks the questions inside the Docker image. The shell part starts Docker Compose.
- `e2e`: tests that run the package in `wrangler dev` and in the server, against fake outside services.

## Traps

- An update replaces the `kiskadee` package and nothing else. The `wrangler.toml` and `worker.js` of existing installs stay as they are, so a new version must work with old copies of them.
- Migrations run before the new Worker is live. Add a new numbered file, never edit a released one, and keep the schema usable by the previous version.
- `npm/node.js` has only the parts of D1 and the Workers runtime that `crates/worker` uses. When the Worker needs a new part, add it there too.
- `KISKADEE_KEY` signs the ping URL of every job. Changing `Key::job_token` breaks all of them.
- The parser rejects unknown keys in `kiskadee.toml`. Removing or renaming a key stops the deploy of everyone who uses it.
- The default limit of 40 sites comes from the 50 requests of a run: 40 checks, 8 messages and 2 domain requests. A new request in a run has to fit in that.
- Webhook URLs and tokens are secrets. Never put a request URL or the body of an answer in an error.
- `setup.sh` runs through `curl | bash`, so stdin is the script. Read answers from `/dev/tty`.
- `setup.sh` and `example` reach users with the next release. `docs` and the README reach them on merge to `main`, so don't merge docs for a setting long before its release.

## Commands

You need Rust, Node.js 24.15 or later, and `cargo install worker-build --version 0.9.0`.

```sh
cargo fmt --all
cargo clippy -p kiskadee-core --all-targets -- -D warnings
cargo clippy -p kiskadee-worker --target wasm32-unknown-unknown -- -D warnings
cargo test -p kiskadee-core
./scripts/pack.sh
cd e2e && npm ci && npm test
shellcheck setup.sh
```

`e2e` tests the package in `npm`, so run `scripts/pack.sh` after each change in `crates`.

To use the Worker by hand, copy `example` to a folder outside the repository, set `kiskadee` in its `package.json` to `file:<repository>/npm`, put `KISKADEE_KEY` (32 characters or more) and the channel secrets in `.dev.vars`, and run `npm install && npm run dev`. The schedule doesn't run locally. Start a run with `curl "http://localhost:8787/cdn-cgi/handler/scheduled?time=<milliseconds>"`, one minute later each time.

To use the server by hand, run `node npm/server.js <folder>` with Node.js 24.15 or later. The folder needs a `kiskadee.toml` and a `.env`.

To try `setup.sh`, set `HOME` and `XDG_CONFIG_HOME` to an empty folder and unset `CLOUDFLARE_API_TOKEN`. With a real login, the script deploys to that account. For a server, build the image first with `docker build -t ghcr.io/matx64/kiskadee .`.

## Tests

The rules are tested in `crates/core` with one table for each rule, and the whole flow in `e2e`, on Cloudflare and on the server. Add a row or a step before you add a test. Copy, styles and defaults get no tests.

## Docs

The code is the source of truth. When a change makes a sentence in the docs wrong, fix it in the same change. Don't add files.

- `docs/setup.md`: install on Cloudflare or a server, channels, update and remove. Released copies of `setup.sh` link to it, so keep its path.
- `docs/reference.md`: every key, pings, the API, and what Kiskadee does.
- `docs/agent-setup.md`: what an agent does to install Kiskadee for a user. The README prompt links to it, so keep its path.

Write plain, short sentences for someone who has never seen the project. Use no comments in code.

## Release

Change the version in `Cargo.toml`, run `scripts/pack.sh`, commit the files it changes, and push a `v*` tag. CI builds the package and publishes the release with `setup.sh` and `example.tar.gz`, and pushes the Docker image to `ghcr.io/matx64/kiskadee`.
