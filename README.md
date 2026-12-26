# edgegauge

Read-only monitoring for edge servers, starting with a phone and a cloud ARM VM, over Tailscale.

Status: v0.1 is being built. Reading the machine, the history, the page and plugins work on a PC, and the sandboxed
service was tried in containers and a virtual machine. It is not installed on any server yet, and nothing is released.
To build and run it see [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md), to install it [`docs/INSTALL.md`](docs/INSTALL.md),
to keep several machines up to date [`docs/UPDATE.md`](docs/UPDATE.md).
The decisions are in [`docs/DESIGN.md`](docs/DESIGN.md).

## What it will be

- **Agent**: one static Rust binary per server. It reads the machine, keeps a local history of limited size, serves a
  versioned JSON API and the web page, and never changes the host's settings or services. ARM64 comes first; x86_64 and
  other distros are listed as supported only once tested.
- **Web page**: embedded in the agent, so agent and page always ship as one version.
- **Plugins**: device-specific figures (a phone's battery and charge limit, an A/B boot slot, a watchdog) come from
  plugins kept in the device's own project, in any language, through one versioned JSON format. To write one, see
  [`docs/PLUGINS.md`](docs/PLUGINS.md).
- **Hub** (v0.3): pulls every agent's API, keeps the long history, serves one page for all devices and sends alerts. Its
  history limit is the only setting that can be changed from a page.

Access is over the tailnet only.

## License

AGPL-3.0-or-later (see [`LICENSE`](LICENSE)): changes to edgegauge, also those only run as a service over a network,
must be published under the same license. Plugins are separate programs that exchange JSON with the agent and may use
any license.
