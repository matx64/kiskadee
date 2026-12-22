# Contributing

Kiskadee is a Rust Worker, packaged with a small JavaScript entry point. To run the tests you need Rust and Node.js.

```sh
cargo install worker-build --version 0.9.0
cargo test -p kiskadee-core
./scripts/pack.sh
cd e2e && npm ci && npm test
```

## Layout

`crates/core` has the configuration, schedule and alert rules. `crates/worker` has the Worker. `npm` is the package, with the Durable Object in `npm/index.js` and the styles and fonts in `npm/assets`. It is what `scripts/pack.sh` builds.

`setup.sh` is the setup script. It downloads the files in `example` from the latest release, so a change there reaches new users with the next release. The script itself is live as soon as it is on `main`.

## Release

Change the version in `Cargo.toml` and in the URL in `example/package.json`, run `scripts/pack.sh`, commit, and push a `v*` tag.
