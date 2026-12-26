# Changelog

All notable changes to this project are written here, in the form of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [SemVer](https://semver.org/).

## [Unreleased]

## [0.1.0-beta.3] - 2026-12-26

The page tells laptops and desktops from servers.

### Added

- A machine is also told to be a laptop or a desktop, by its firmware or by `kind` in the configuration. A hub
  from before does not read these two: update it as well.

### Tested

- A laptop is told to be one; the other kinds with made-up firmware.
- With v0.1.0-beta.2: installing from GitHub, updating, the hub, a restart and removing on a clean ARM64
  Debian 13; the service attacked at full load on Alpine and Oracle Linux; and the address filter, SELinux,
  a wrong clock and a restart in an Oracle Linux 10 virtual machine.

### Known issues

- An ARM64 virtual machine whose firmware says desktop is shown as one: set `kind = "server"`.
- The other ones of v0.1.0-beta.2.

## [0.1.0-beta.2] - 2026-12-26

Two changes to the page, after a first day with a hub.

### Added

- The closed list of cores says from what to what frequency they run now.

### Fixed

- In a hub's list the pixel is red only for a machine that does not answer; one with a problem shows the
  problem's sign beside the word.

### Tested

- The list and the cores on the page of a real hub with three machines, at a phone's width.
- `edgegauge hub <machine>` between a PC and an ARM64 cloud server, there and back over SSH.
- The install command of v0.1.0-beta.1, from GitHub, on clean Arch Linux, Debian 13 and Oracle Linux 10.

### Known issues

- The ones of v0.1.0-beta.1, but for moving the hub, which works between real machines. The history that
  is missing after a restart without the internet is #1.

## [0.1.0-beta.1] - 2026-12-26

The first version for others to try: a page with what a Linux machine is doing and has been doing, for
your tailnet only. It reads and never changes the machine. How it got here is in the git history.

### Added

- **The page**: CPU and each core, memory, network, disks and temperatures with their charts, what is
  wrong first, and services that failed. English and Portuguese, made for a phone too.
- **The history**: up to 1 GB on each machine, years of figures, safe from power cuts.
- **One command to install** (`install.sh`), and then `edgegauge setup`, `update` and `remove`. The
  port is opened to the tailnet only, in `firewalld` or `ufw`.
- **Signed versions**: an update is taken only with the project's signature, never an older one, and the
  version from before comes back by itself when the new one does not answer.
- **A hub**: one machine shows all of them and keeps a copy of their history, up to 5 GB together.
  `edgegauge hub` and `edgegauge device add|remove|list`; `edgegauge hub <machine>` moves it over SSH.
- **Plugins** for what only one device has, in any language: `docs/PLUGINS.md`.
- **A JSON API**, versioned, with its schemas in `schema/`.
- For a person with several machines: `scripts/publish-update` signs what GitHub built and puts it on
  all of them, and `scripts/publish-release` publishes that same version.

### Security

- The service has no privileges, cannot write outside its own directory, takes connections only from the
  tailnet and the machine itself, and is limited to 128 MB of memory and half a processor.
- What a request, a plugin, or a machine that a hub follows can make it do is limited:
  `docs/threat-model.md`.

### Tested

- Installing, updating, a broken version, the hub, the firewall and removing, in containers with Arch
  Linux, Debian 12 and 13, Ubuntu 24.04, Fedora 43 and Oracle Linux 10 (x86-64).
- In daily use on a PC (Arch Linux), an ARM64 cloud server (Oracle Linux 10) and a phone with
  postmarketOS (ARM64).

### Known issues

- Moving the hub over SSH was tried only on made-up machines.
- A machine without a battery-backed clock records nothing after a restart until it reaches the internet
  and sets its clock.
- The hub forgets a machine's last figures when it restarts, until that machine answers again.
- Losing power while a new version is being checked leaves it in place, unchecked.
- There are no alerts yet: a problem shows only on the page.
- Virtual machines often report no temperature and no processor frequency.
