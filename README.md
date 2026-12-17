# edgegauge

Read-only monitoring for edge servers, from phones to x86 boxes, over Tailscale.

Status: design only, no code yet. The decisions so far are in [`docs/DESIGN.md`](docs/DESIGN.md).

## What it will be

- **Agent**: one static Rust binary per server (ARM64 or x86_64, phone or desktop). It reads the machine, serves a
  versioned JSON API and the web page, and never changes anything on the host.
- **Web page**: embedded in the agent, so agent and page always ship as one version.
- **Plugins**: device-specific figures (a phone's battery and charge limit, an A/B boot slot, a watchdog) come from
  plugins kept in the device's own project, in any language, through one versioned JSON format.
- **Hub** (later, once there is more than one device): pulls every agent's API, keeps the history and serves the same
  page for all devices.

Access is over the tailnet only.

## License

AGPL-3.0-or-later (see [`LICENSE`](LICENSE)): changes to edgegauge, also those only run as a service over a network,
must be published under the same license. Plugins are separate programs that exchange JSON with the agent and may use
any license.
