# Design decisions

Taken on 2026-12-17, after comparing existing tools and researching the architecture. The first user is the
`hanoip-mainline-server` project (a Moto G60 run as a headless server), whose Python dashboard this replaces.

## Decided

| Topic | Decision | Why |
|---|---|---|
| Name | `edgegauge`: repo, crate, binary, `edgegauge.service`, `/usr/lib/edgegauge/plugins.d/`, schema ids `edgegauge.*/v1` | English, one word, free on crates.io, no GitHub repo with that name; "edge" = small devices outside a datacenter, "gauge" = a read-only meter |
| Repos | One repo for agent, web page, API schema and (later) the hub. Device plugins stay in each device's project | Agent and page ship as one version; two repos would make API compatibility the main risk |
| Scope | Read-only. No actions, no shell, no command built from request data | Security model of the current dashboard; actions can come later as a separate decision |
| Build vs adopt | Build | Beszel has no custom metrics yet (PR henrygd/beszel#2562 open) and keeps 1-minute history; Netdata is heavy and its dashboard is not open source; Cockpit, ServerBee and Glances AMP run commands. Revisit Beszel if #2562 lands |
| Language | Rust, axum on a `current_thread` Tokio runtime; static musl builds with mimalloc for generic releases | Small footprint, one binary for every distro |
| Collection | Read `/proc` and `/sys` directly, each reader returns `Option` → JSON `null`; systemd state over D-Bus (`zbus_systemd`), not `systemctl` | A value that cannot be read is `null`, never estimated; `sysinfo` hides what it read |
| Plugins | Two channels, one format (`edgegauge.plugin/v1`, JSON Schema): exec plugins that print JSON (timeout, stdout cap, clean env, nothing from requests), and `/run/edgegauge/metrics.d/*.json` files written atomically by privileged units, each with a `ttl_s` | Language-agnostic, kept in another repo; root writes, the agent only reads |
| API | `/api/v1/status`, `/api/v1/capabilities`, `/api/v1/schema`, `/healthz`; GET only; JSON Schema generated from the Rust types and diffed in CI; MINOR versions only add fields | The API is the contract for the single device now and the hub later |
| Live updates | Poll every 1 s while the page is visible, as today; sample only while someone asks | Already proven on the phone; SSE can be added later as a MINOR change |
| Access | Tailscale only. Bind to the tailnet address after it exists (`tailscale wait` / `tailscale-online.target`); `Host` header check; no CORS headers; systemd sandbox with `DynamicUser` and `IPAddressAllow=100.64.0.0/10 fd7a:115c:a1e0::/48` | Single user: being on the tailnet is enough. `tailscale serve` not used for now: its HTTPS publishes the host name in CT logs |
| History | Not on the agent (at most a RAM ring for the live charts). Lives on the hub | No flash wear, no state under an immutable `/usr` |
| Multi-device | Later, a hub pulls each agent and serves the same page from one origin | No CORS or mixed content in the browser; agents need no change. Not started until a second device exists |
| License | AGPL-3.0-or-later | Contributions stay public, including changes only run as a network service (plain GPL would not cover that); plugins are separate programs and keep their own license |
| Not now | Prometheus `/metrics`, SSE, per-user permissions, actions | No user for them yet |

## Open

- Where the hub runs: if only the phone is always on, history goes back to its flash and this changes.
- Whether the repo goes public (it exists on GitHub, private, empty).
- Migration in `hanoip-mainline-server`: run edgegauge beside the Python dashboard on another port until the figures
  match (`scripts/test-dashboard*` as the reference), then remove the Python one.

## To measure before relying on it

- Binary size and idle RSS of the agent on aarch64.
- Whether Duranium ships `tailscale-online.target`.
- Whether `systemd1`/`sysupdate1` answer over D-Bus to a `DynamicUser` on Duranium.
