# Development

## Build, check, run

Rust stable (edition 2024), `node` (only to check and test the page's scripts), and `python3`, `jq` and
`curl` (only for the tests of `scripts/`).

```sh
scripts/check                              # format, clippy, tests, the page's scripts and tests, private data
cargo run -- serve --demo fixtures         # http://127.0.0.1:8470 with made-up figures
cargo run -- serve --demo fixtures --demo-state problem   # or attention, first-run, nulls
cargo run -- serve                         # the machine you are on
cargo run -- serve --address tailnet       # on the addresses of tailscale0, as installed
cargo run -- schema schema                 # rewrite schema/*.json after changing a type
```

`scripts/check` is the one check: run it before every commit and push. To change the port, copy
[`config/edgegauge.example.toml`](../config/edgegauge.example.toml) and pass it with `--config`.

The page is embedded when the binary is built: after editing `web/`, stop the server and run it again.

A plain release build keeps the build machine's paths, the user name among them, in its panic
messages. For a binary that leaves your machine, a static one, for ARM64 unless `x86_64` is given:

```sh
scripts/build-release                          # builds, checks it for private paths, gives size and sha256
```

It is linked by `rust-lld`, so no C cross compiler is needed, and two checkouts in different places
give the same bytes. To run the tests of that target under QEMU:

```sh
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld \
CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_RUNNER=qemu-aarch64-static \
cargo test --locked --release --target aarch64-unknown-linux-musl
```

## The service

`scripts/check` only guards what `packaging/` says, and attacks a debug agent on loopback with little
load (`scripts/test-limits`, with `tests/service/attack.py`). After changing the unit, how the agent
listens, or what bounds a request, run the service for real and at full load (rootless `podman`):

```sh
scripts/test-service           # alpine (musl, like the phone) and oracle (like the VM), about 25 min
scripts/test-service-vm        # KVM, 1 GB image: the address filter, SELinux, the clock, a reboot
```

The second one installs by the commands of [`INSTALL.md`](INSTALL.md), so it tries that page too.

In the demo, a `period` query answers the fixture of that period moved to end now; a `from`/`to`
query, and the states `first-run` and `nulls`, answer gaps. There is one set of history fixtures:
each curve is moved to end at the figure of the chosen state, and a series with no figure there
answers gaps.

## The commands and a release

`edgegauge setup|update|remove|hub|device` run the text of `packaging/hub.sh` and `install.sh`, which the
program holds. `scripts/check` tests them on made-up machines; after a change, install for real, on clean
systems (rootless `podman`, about 15 min):

```sh
scripts/build-release x86_64 && scripts/test-install-systems
```

A release is what your devices run already. With the version in `Cargo.toml` and its entry in
`CHANGELOG.md` pushed, a pre-release from `beta` and a finished one from `main`:

```sh
scripts/publish-update beta               # signs it and puts it on your devices
scripts/publish-release v0.1.0-beta.1     # the same signed bundle, for all; the tag is on GitHub already
```

## Who owns which file

The four lots change only their own files. Each contract is written at the top of its module.

| Owner | Files | What it does |
|---|---|---|
| B, reading the system | `src/collect/`, `src/state.rs`, `Cargo.toml`, `Cargo.lock` | Reads `/proc`, `/sys`, D-Bus; decides problems and `since_s` |
| C, history | `src/history/` | The history file, its levels, limit and queries |
| D, page | `web/`, a test folder beside it if wanted, new `fixtures/status-*.json` | The page |
| E, plugins | `src/plugins/` | Runs exec plugins, reads `metrics.d` |
| Base | everything else: `src/*.rs` (API types, series, queries, config, server, agent, sums, demo, CLI), `src/server/`, `build.rs`, `schema/`, the other `fixtures/`, `tests/`, `scripts/` | The contracts and the wiring |

- **A base file needs a change** (a new figure, series or problem code): one person makes it in its
  own commit, with schema and fixtures, and the others merge it. Do not patch it inside a lot.
- **Dependencies**: only B adds them (it needs `zbus_systemd`, and a crate for `statvfs`, as std has
  none and `unsafe` is forbidden). `tokio` already has `process`, `io-util`, `time` and `sync` for
  the others. If C or E need a crate, ask B.
- **`CHANGELOG.md`** is everyone's: `.gitattributes` merges both sides' lines.
- A new module's tests go in the module; `crate::testing::TempDir` gives them a directory.
- External things (D-Bus, `statvfs`, a clock) sit behind a small trait in the lot that needs them,
  with a named fake in its tests. Tests need no network and no root.

## How the parts meet

```
Collector::read ─┐                      ┌─ GET /api/v1/status
Plugins::collect ┼─> Agent (agent.rs) ──┼─ GET /api/v1/history
History <────────┘   Judge, sums        ├─ GET /api/v1/capabilities      (server::Source)
collect::blocks ────(when asked)────────┴─ GET /api/v1/block-devices
```

Every 10 s the sampler reads the machine and the plugins. The agent records the figures under their
series ids, keeps up the plugins' daily sums and judges the result. A sum is read from the history
once a day and then follows the samples (`sums.rs`). A status request
reads the machine again, at most about once a second, and judges that reading too; plugin figures
are those of the latest sample. The server only knows `server::Source`, which the agent, the demo
and the tests' fake implement.

## For the page (lot D)

- Files under `web/` are embedded as they are and served by their path; `/` is `index.html`. A new
  extension needs a line in `build.rs` (a base file).
- Tests go in `web/tests/`, which is not embedded, or in a folder beside `web/`. `scripts/check-page`
  runs every script there with `node --test`; a helper script is run too, so it must do no harm alone.
- The Content Security Policy allows only the agent's own files: no inline script or style, no
  `style` attribute. Setting `element.style.width` from a script is allowed.
- Words are the page's job: the API sends codes (`problems[].code`, `section`, `unit`,
  `plugins[].failure`), and only plugins send texts, in `en` and `pt-BR`. Show an unknown code
  generically, so that a newer agent does not break the page.
- `null` reads "no data". A list that is `null` could not be read; an empty one was read and is empty.

## Adding a figure, from reader to page

1. **Type** (`src/api.rs`, base): an `Option` field with its unit in the name (`fan_rpm`).
2. **Reader** (`src/collect/`): fill it from a file under the collector's root, with a test that uses
   a made-up tree. What cannot be read stays `None`. A field of an existing struct reaches the answer
   by itself; a new top-level part also needs a line in `status_of` (`src/agent.rs`, base).
3. **History** (`src/series.rs`, base), if it is charted: a `SeriesId` variant, its text in both
   directions, and a line in `points`.
4. **State** (`src/state.rs`), if it can be wrong: the rule. A new kind of problem needs a
   `ProblemCode` (`src/api.rs`).
5. **Contract**: `cargo run -- schema schema`, and add the field to `fixtures/status-*.json`
   (the tests fail until both are done).
6. **Page** (`web/`): show it, in both languages, with "no data" for `null`.

A figure that only one device has is not added here: it belongs in that device's plugin.
