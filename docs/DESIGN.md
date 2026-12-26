# Design decisions

First taken on 2026-12-17, after comparing existing tools and researching the architecture. The first user is the
`hanoip-mainline-server` project (the phone, a Moto G60 run as a headless server), whose Python dashboard this replaces.
The second machine is an Oracle Cloud ARM VM.

**Changed on 2026-12-24:** the agent now keeps history and samples all the time (before: no history, sampling only while
someone asked), so that figures survive a hub outage and are there before the hub exists. The hub runs on the VM and has
one setting that writes, its history limit (before: read-only everywhere).

## Stages

| Version | What it brings | Done when |
|---|---|---|
| v0.1 | The agent and its page on the phone, with the phone's plugin | The figures kept match the Python dashboard's JSON over 7 days, side by side on another port, with no unexplained difference; then the Python one is removed. The repo opens to the public with this release and is private until then |
| v0.2 | The agent on the VM, with container states (Podman) | Open: the agent runs there since 2026-12-26, the container states are missing |
| v0.3 | The hub: one page for all machines, long history, alerts | Open: the page and the history are there since 2026-12-26; the limit chosen on the page and the alerts are missing |

Until v0.3 each machine has its own page. x86 and other distros are listed as supported only once tested.

## Decided

### Base

| Topic | Decision | Why |
|---|---|---|
| Name | `edgegauge`: repo, crate, binary, `edgegauge.service`, `/usr/lib/edgegauge/plugins.d/`, schema ids `edgegauge.*/v1` | English, one word, free on crates.io, no GitHub repo with that name; "edge" = small devices outside a datacenter, "gauge" = a read-only meter |
| Repos | One repo for agent, web page, API schema and (later) the hub. Device plugins stay in each device's project | Agent and page ship as one version; two repos would make API compatibility the main risk |
| Scope | Agents are read-only: no actions, no shell, no command built from request data. The only exception is the hub's history limit (see Hub) | Security model of the current dashboard; actions can come later as a separate decision |
| Build vs adopt | Build | Beszel has no custom metrics yet (PR henrygd/beszel#2562 open) and keeps 1-minute history; Netdata is heavy and its dashboard is not open source; Cockpit, ServerBee and Glances AMP run commands. Revisit Beszel if #2562 lands |
| Language | Rust, axum on a `current_thread` Tokio runtime; static musl builds, with musl's own allocator | Small footprint, one binary for every distro. mimalloc was tried and left out (see Measured) |
| License | AGPL-3.0-or-later | Contributions stay public, including changes only run as a network service (plain GPL would not cover that); plugins are separate programs and keep their own license |
| Not now | Prometheus `/metrics`, SSE, per-user permissions, actions, a logs section | No user for them yet |

### Agent

| Topic | Decision | Why |
|---|---|---|
| Collection | Read `/proc` and `/sys` directly, each reader returns `Option` → JSON `null`; systemd state over D-Bus (`zbus_systemd`), not `systemctl` | A value that cannot be read is `null`, never estimated; `sysinfo` hides what it read |
| Items in v0.1 | What btop shows (CPU total and per core, frequency, temperatures, load, memory, swap, disks with use and speed, network, processes), uptime, versions, failed services, and the phone's plugin | The daily view of a server. AdGuard, ping, Wi-Fi, backup and update checks come back later as plugins; until then they are missing from the page once the Python dashboard goes |
| Processes | Program name only; the command line is never read | A command line can hold secrets |
| Sampling | All the time, one sample every 10 s, with or without a page open | The history needs it. The Python dashboard already runs a sampler for the day's energy |
| Live updates | The page polls every 1 s while it is visible; these extra readings do not go into the history | Already proven on the phone; SSE can be added later as a MINOR change |
| History | A local file of at most 1 GB, written in blocks every 5 minutes; at the limit the oldest data goes first. The limit is set in the agent's configuration file | Few flash writes; a power cut loses at most 5 minutes. Measured with a simulated year of 150 series, on a PC: about 55 MB after the first year and 4 MB more each later one ([`HISTORY.md`](HISTORY.md)) |
| Where it is stored | `StateDirectory=edgegauge`, in `/var` | Works with `DynamicUser`: systemd keeps the directory and gives it to the service's user at each start. `/usr` stays immutable, and the file survives an image update |
| Samples before the clock is right | Shown on the page, never written to the history until the clock is synchronised | The phone starts with a wrong date until the network sets it; wrong times would corrupt the levels. `timesyncd`'s marker is looked for at every sample; `timedated`, which speaks for chrony too, is asked once a minute until it says yes, or it would never stop |
| History from a newer version | Never changed: the older agent leaves the file alone and starts another one. All files count together towards the 1 GB, and the oldest goes first | The phone's image can roll back by itself, and a rollback must not cost the history |
| State of an item | The agent, not the page, decides ok / attention / problem | Page, hub and alerts always agree |

History levels:

| Age | One point every | Kept |
|---|---|---|
| Up to 7 days | 10 s | The value |
| Up to 30 days | 1 min | Mean, minimum, maximum |
| Up to 1 year | 15 min | Mean, minimum, maximum |
| Beyond | 1 h | Mean, minimum, maximum |

Minimum and maximum are kept so that a mean does not hide a peak.

### Plugins

| Topic | Decision | Why |
|---|---|---|
| Channels | Two channels, one format (`edgegauge.plugin/v1`, JSON Schema): exec plugins that print JSON (timeout, stdout cap, clean env, nothing from requests), and `/run/edgegauge/metrics.d/*.json` files written atomically by privileged units, each with a `ttl_s` | Language-agnostic, kept in another repo; root writes, the agent only reads |
| State | Each plugin gives the state (ok / attention / problem) of its own items | Only the plugin knows the device's limits |
| Phone's plugin | Rust, in the `hanoip-mainline-server` repo: battery, power, charge limit, boot slot, watchdog | Device code stays with the device. The six other Python programs there are ported later (its issue #62) |
| Day energy, time above the charge limit | Computed by the agent from the history. The plugin declares, in the plugin format, which of its figures to add up and how | The plugin keeps no state of its own, and the agent needs to know nothing about batteries |
| How a plugin declares a sum | A list `sums` in its report. `daily_energy`: the integral of one item in W, in Wh. `daily_time_above`: the seconds one item was above another of the same unit, the limit being an item itself; with `while` naming a boolean item, only while that one is true (added on 2026-12-25: a charge resting above the limit is normal, so only the time spent charging means anything). A boolean is kept in the history as 0 and 1. Per local day; the result is one more item of that plugin, `null` with no history or no synchronised clock. Only measured time counts: across a gap a sample stands for one interval (settled on 2026-12-24) | Covers both figures with nothing about batteries in the core; a day with holes adds up to less, never to a guess |
| AdGuard | A plugin, later | Its login never enters the core |

### API and page

| Topic | Decision | Why |
|---|---|---|
| API | `/api/v1/status`, `/api/v1/capabilities`, `/api/v1/schema`, `/healthz`, and a way to read the history, which the hub needs; GET only on the agent; JSON Schema generated from the Rust types and diffed in CI; MINOR versions only add fields | The API is the contract for the single device now and the hub later |
| Format | `/api/v1/status` starts clean, not compatible with the phone's `/api/status` | Only the old page reads the old format. The 7-day comparison needs a table that maps old fields to new ones |
| Page order | "Is everything all right?" with the list of problems first, then the main figures, then details opened on demand | The answer comes before the numbers |
| Look | Touch first, in the colours and font of the owner's terminal (since 2026-12-25; before: neutral greys and Inter): a list of machines, each opening its own detail, with charts as panels of lit lamps (since 2026-12-25; before: thin lines) and the period in reach of the thumb; list and detail side by side on a PC. Dark by default with a light option. Rules and reference in [`PAGE.md`](PAGE.md) | Chosen by the owner on 2026-12-24 among five mockups, terminal styles included: the page is mostly opened on a phone, for a few seconds. Colours and font approved by the owner on 2026-12-25, seen on the phone |
| One machine | Until the hub exists the page opens on the machine's detail, with no list | A list of one is a wasted tap |
| Languages | English and Portuguese, by the browser's language; English for all others | |

### Hub

| Topic | Decision | Why |
|---|---|---|
| Where | On the VM, which also runs its own agent | Always on, saves the phone's flash from the long history of all machines, and still shows the last state when the phone is down |
| What it is | The agent itself, with the machines it follows in its configuration; no second service or port (settled on 2026-12-26) | One address to open, one program to update |
| Changing machine | Three lines at the top right, shown only on a hub: a list with each machine's state. A machine that is silent keeps its last figures, with their age | Asked for by the owner |
| Which machines | A list in `hub.toml`, a name, an address and a limit each, which `edgegauge device` writes as root | The agent cannot find them: `tailscaled`'s socket is hidden from it |
| Which machine is the hub | `edgegauge hub` there, or `edgegauge hub <machine>` from the owner's, over `ssh`; one at a time (settled on 2026-12-26) | The master decides without having to be the hub, and nothing listens for orders |
| Collection | Pulls each agent every 10 s; after an outage, fetches what it missed from the agent's local history | No CORS or mixed content in the browser: one origin serves the page. What is older than 7 days is not fetched: the hub was away that long, or is new |
| History limit, today | Up to 1 GB for each machine and 5 GB for all, set by `device add --cache`, in a directory of its own, with the agent's four levels | The agent's code as it is; years of history |
| History limit, later | Chosen on the hub's page: 1, 5, 10 or 20 GB, default 5 GB; asks for confirmation before a smaller limit deletes data | The VM has the space |
| The one write | Only that limit, only on the hub, only those four values, checked by the server and refused when the request comes from another site | Everyone on the tailnet can change it, as there are no users; fixed values keep the damage small |

### Alerts

| Topic | Decision | Why |
|---|---|---|
| Who sends | The hub, to Telegram, with its own bot | The phone's bot token never goes to the cloud |
| When | On "problem" and on return to normal; "attention" shows on the page only | Few messages, each worth reading |
| Machine without answer | Decided by the hub | A dead agent cannot report itself |
| Who watches the hub | The phone warns when the hub's machine is down | If the phone and the VM are down together, nobody warns |

Starting thresholds:

| Item | Attention | Problem |
|---|---|---|
| Disk used | 85% | 95% |
| Memory available | under 15% | under 7% |
| Failed service | any | one marked essential |
| Machine without answer | 1 min | 3 min |
| Temperature and battery | the phone's existing limits | the phone's existing limits |

Thresholds and essential services are set in the agent's configuration file. On the phone the essential ones are SSH,
Tailscale and AdGuard: without them it cannot be reached, or the home has no DNS.

### Access and install

| Topic | Decision | Why |
|---|---|---|
| Access | Tailscale only. Listen on the addresses of `tailscale0`, IPv4 and IPv6, never on another; `Host` header check (the listen address, names without a dot, names under `.ts.net`); no CORS headers; systemd sandbox with `IPAddressAllow` set to the tailnet's ranges and localhost, for plugins that ask a local service | Single user: being on the tailnet is enough. `tailscale serve` not used for now: its HTTPS publishes the host name in CT logs |
| Waiting for the address | The agent does it (settled on 2026-12-25): it looks at the interface every 5 s, listens when an address appears and stops when it goes. No `tailscale wait` in the unit | The phone's image has no `tailscale-online.target`. Sampling and history start at boot without the tailnet, and a restarted `tailscaled` or a new address needs no restart. The interface is asked, so nothing is started and `tailscaled`'s socket is not needed |
| Connections | 24 at once and 8 from one address, over every address the agent listens on; 10 s for a request's head, which also ends an idle connection; past 60 s a connection finishes the answer it is on, within another 60 s (settled on 2026-12-25) | A browser opens 6, and one device has two addresses, so another still gets in. A phone on a slow relayed connection has a minute or more for any answer; a client that does not read is cut. Each send buffer is 64 KiB: left to the kernel it grows to 2.5 MB, and what is not read counts in the service's memory |
| The service's user | `DynamicUser=` with a user `edgegauge` named in `sysusers.d`, which systemd then uses | On musl there is no NSS: the D-Bus daemon cannot look a dynamic user up and drops the connection, and failed services and the clock go missing without an error |
| `metrics.d` | `/run/edgegauge/metrics.d`, root's, made by `tmpfiles.d` | There at boot for privileged writers, with or without the agent, and kept when it restarts |
| Installing | One script, `install.sh`, which the program also holds for `setup`, `update` and `remove`; versions come from GitHub Releases, signed by the owner's key or a spare one kept away from the machines (settled on 2026-12-26) | A stolen GitHub account cannot reach who has it installed. No container: it would need most of the host open to measure it |
| Hub's sandbox | Wider than the agent's: it must also reach Telegram | The tailnet-only address filter would block the alerts |
| On the phone | A package inside the image | `/usr` is immutable |
| On the VM | Directly with systemd, not in a container | A container would need wide access to the host to measure it |
| SELinux and firewall | Both stay on and are respected: SELinux enforcing, the port open to the tailnet only | They protect a machine that faces the internet |

### Sandbox

`systemd-analyze security` rates the unit 1.5 (10 is no sandbox). What stays open, and why:

| Left open | Why |
|---|---|
| `AF_INET`, `AF_INET6` | It serves the page |
| `AF_UNIX` | D-Bus: failed services and the clock |
| `AF_NETLINK` | Listing the addresses of `tailscale0` |
| `PrivateNetwork=` | The tailnet and the network's figures are the host's |
| `IPAddressAllow=` beyond localhost | The tailnet's two ranges |
| `ProtectProc=`, `ProcSubset=` | The busiest processes and `/proc/stat` are figures |
| `PrivateUsers=` | It would show every process's user as `nobody` |
| `ProtectHome=read-only`, not `yes` | `yes` hides the disk of `/home` |
| `DeviceAllow=char-rtc r` | Added by `ProtectClock=` itself |
| `RootDirectory=` | It reads the host's `/proc`, `/sys` and mounts |

Also shut, beyond what is rated: `/run/tailscale` is out of sight and no core is dumped.
`RestrictNetworkInterfaces=lo tailscale0` was tried and left out (2026-12-25, in a virtual machine):
systemd looks the names up once, at the start, so a `tailscale0` made later, at boot or by a
restarted `tailscaled`, stayed blocked until the service was restarted.

SELinux does not confine the service (it runs as `unconfined_service_t`); an own policy was not
written.

## Measured on 2026-12-24

| What | Result |
|---|---|
| `tailscale-online.target` | Missing from the phone's image (tailscaled 1.106.7 present); present on the VM |
| The VM | Oracle Linux 10.3, systemd 257, Podman 6.1.4, 4 cores, 23 GB RAM, about 165 GB free |
| The Python dashboard's service on the phone | About 40 MB (cgroup memory) |

## Measured on 2026-12-25, on a PC

| What | Result |
|---|---|
| Release binary, `aarch64-unknown-linux-musl` | 2.3 MB, static |
| Memory of the agent, idle, x86-64 musl, 38 MB of history | 3.0 MB resident, at most 9 MB under load |
| The sandboxed service in rootless containers (musl with systemd 263, Oracle Linux 10 with 257) | The status shows the same figures inside and outside the sandbox. The address filter and the clock cannot be tried there |
| The same in an Oracle Linux 10 virtual machine (x86-64) | Installed by `INSTALL.md`; the address filter drops a LAN neighbour in and out; SELinux enforcing with no denial; a wrong clock writes nothing and the history starts when it is set; kept over a reboot |
| The same with mimalloc 3 as allocator | 9.0 MB resident, 15 MB under load; about 20% less CPU under a load of 5000 status and 80 history requests in a row. Not worth it: it would also need a C cross compiler |

## Measured on 2026-12-26, on the VM

| What | Result |
|---|---|
| Installed by `INSTALL.md`, then updated by `scripts/publish-update` | The figures are read, with 3.8 MB of memory right after a start and no unit failed. SELinux logged no denial |
| Who reaches port 8470 | The tailnet. Not the VM's public address, nor a container on it |

## To measure before relying on it

- Idle memory of the agent on the phone (measured only on a PC).
- Whether systemd (`systemd1`, `sysupdate1`) answers over D-Bus to the service's user on the phone.
- Whether the phone's kernel enforces the address filter (`INSTALL.md` says how to tell).
- The figures under the sandbox on the phone's own hardware: sensors, power supplies, its plugin.
- The size of the history on the phone.
- The cost of continuous sampling on the phone, in CPU and battery. Exec plugins count: they now run with no page open.

## Open

For v0.1:

- Whether the newer agent joins the file an older one wrote during a rollback, or only reads it.
- Temperature limits on machines without a plugin: the core reads the sensors, but only the phone has limits today.

For v0.2:

- How to read containers. A rootless Podman's containers belong to one user, and the agent's `DynamicUser` cannot see
  them. Access to that user's Podman socket would also give control over the containers. Candidate: a small unit run by
  that user writes the states to `metrics.d`, which today only privileged units can write to. The agent also refuses a
  file there that neither root nor its own user owns, so it would refuse what the Podman user writes: this idea needs
  either a trusted user named in the configuration, or another way.
- What "done" means for v0.2, and later for v0.3.

For v0.3:

- What on the phone watches the hub, since the agent sends nothing, and whether a stopped hub on a running VM counts.
- When a value hovers around a threshold: how long it must hold before a message, and whether going from problem to
  attention counts as a return to normal.
- The history levels on the hub, and whether its limit is for all machines together or for each.
