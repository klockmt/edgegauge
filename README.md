# edgegauge

Read-only monitoring for edge servers, starting with a phone and a cloud ARM VM, over Tailscale.

Status: v0.1 is being built. Reading the machine, the history, the page and plugins work, and the sandboxed service
runs on a phone used as a server, on a cloud ARM VM and on a PC. Nothing is released yet.
To build and run it see [`docs/DEVELOPMENT.md`](docs/DEVELOPMENT.md). The decisions are in [`docs/DESIGN.md`](docs/DESIGN.md).

## Install

On Linux with systemd, and Tailscale connected:

```sh
curl -fsSL https://github.com/klockmt/edgegauge/releases/latest/download/install.sh | sudo sh
```

It works from the first release on. Options, the hub that shows all your machines, and how to remove it:
[`docs/INSTALL.md`](docs/INSTALL.md).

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

## Update

GitHub tests and builds every push to `beta`. One machine of yours, the master, checks where that build
came from, signs it and installs it on your devices over the tailnet by SSH.

```sh
scripts/publish-update beta           # every device in the list
scripts/publish-update beta <device>  # one device, by its ssh name
```

`main` is for finished releases; there are none yet. The command lists the new commits and waits for your `y`. Then
it asks for the key's passphrase once, and for each device's `sudo` password.

This is not unattended: nothing updates on a schedule, and no device listens for updates. Each
device checks the signature and refuses an older version, installs, checks that the page and
the figures answer at the tailnet address, and checks again 20 s later that the same process
still runs. If a check fails, it puts the earlier version back by itself.

To go back by hand, on the device as root:

```sh
/var/lib/edgegauge-update/edgegauge-update back
```

Set-up of the master and the devices: [`docs/UPDATE.md`](docs/UPDATE.md). A single machine needs only
`sudo edgegauge update`.

## License

AGPL-3.0-or-later (see [`LICENSE`](LICENSE)): changes to edgegauge, also those only run as a service over a network,
must be published under the same license. Plugins are separate programs that exchange JSON with the agent and may use
any license.
