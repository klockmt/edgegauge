# Threat model: edgegauge
<!-- threat-model-format: 1 -->

Draft of 2026-12-25, taken from [`DESIGN.md`](DESIGN.md), [`PLUGINS.md`](PLUGINS.md) and the code. What no document states
is marked `(assumed)`.

## System
A read-only monitoring agent: one static Rust binary per Linux machine. It reads `/proc`, `/sys` and systemd over D-Bus,
keeps a history on disk, runs the owner's plugins, and serves a JSON API and an embedded web page over HTTP on port 8470.
It listens on the addresses of `tailscale0` only (or loopback), runs as an unprivileged user in a systemd sandbox, and
has no login: being on the tailnet is what grants reading. `tests/`, `fixtures/`, `docs/` and `scripts/test-*` do not ship.

## Principals
- P1 web site: any page the owner's browser visits. Controls: requests from that browser to the agent, DNS answers for its
  own names. Trusted for: nothing.
- P2 LAN neighbour: a device on the machine's network that is not on the tailnet. Controls: packets to the machine.
  Trusted for: nothing.
- P3 tailnet device: any device of the owner's tailnet, perhaps compromised. Controls: every byte of its requests and how
  it reads the answers. Trusted for: reading every figure; not for stopping the agent or changing anything.
- P4 local user: an unprivileged account or service on the machine. Controls: process names, mount and device names it
  may create, files it owns. Trusted for: nothing.
- P5 plugin: a program or report file that root installed. Controls: its output, its processes. Trusted for: running as
  the agent's user; not for stopping the agent or running script in the page.
- P6 owner: root on the machine. Controls: the configuration, the unit, the plugins. Trusted for: everything.

## Assets
- A1 the machine: code run as the agent's user or as root.
- A2 the figures: process names, mounts, services, plugin values; for the tailnet only.
- A3 the availability of the agent and its history.
- A4 the machine's other services: the agent must not starve them (on a phone it runs beside the home's DNS).

## Wanted
- W1 code execution, or a write to the machine, from a request. Where: S1. Why: the agent is read-only.
- W2 a site in the owner's browser reads the figures. Where: S1, S2. Why: A2 is for the tailnet only.
- W3 the agent answers on an address outside the tailnet. Where: S3. Why: it has no login.
- W4 one tailnet device stops the agent, keeps the owner out or loses the history. Where: S1, S6.
- W5 a name or text from P4 or P5 runs as script in the page. Where: S2.
- W6 P4 makes the agent run its program, or gives a report in a plugin's name. Where: S4.
- W7 P4 or P5 makes the agent use memory, CPU, processes or disk without a limit. Where: S4, S5, S6.

## Not wanted
- N1 A tailnet device reads the figures without a login. Reason: accepted, one owner. Source: `DESIGN.md`, "Access".
- N2 HTTP without TLS. Reason: the tailnet encrypts it. Source: `DESIGN.md`, "Access".
- N3 What only the owner's own configuration, unit or root can cause. Reason: P6 is trusted. (assumed)

## Validation
- V1 A finding names the principal, the input it sends, and the path in the code to the result.
- V2 A denial of service counts when it passes the limits of `LIMITS` in `src/server/connections.rs` or of
  `packaging/edgegauge.service`.

## Surfaces
### S1 HTTP server
- paths: `src/server.rs`, `src/server/**`, `src/query.rs`, `src/serve.rs`
- reached by: P1, P3
- input: the request line, headers, the query of the history, the pace of reading and writing
- invariants:
  - I1 Only `GET` and `HEAD` for an allowed `Host` reach a route. Enforced: `src/server.rs` `guard`.
  - I2 A connection is limited in number, age and idle time. Enforced: `src/server/connections.rs` `Gate`, `answer`.
  - I3 A history query has at most 16 series and 1000 points. Enforced: `src/query.rs` `HistoryQuery::parse`.
  - I4 No answer has a CORS header, and each has the content security policy. Enforced: `src/server.rs` `secure_headers`.
- sinks: reading history files, allocating answers

### S2 the page
- paths: `web/*.js`, `web/index.html`, `web/style.css`
- reached by: P4, P5
- input: names and texts inside the API's answers
- invariants:
  - I5 Text enters the document only as text nodes and attribute values. Enforced: `web/dom.js` `create`, `update`.
- sinks: the document

### S3 listening
- paths: `src/listen.rs`, `src/tailnet.rs`
- reached by: P2
- input: the addresses of the interfaces
- invariants:
  - I6 With `--address tailnet` only addresses of the tailnet's ranges on `tailscale0` are listened on. Enforced:
    `src/tailnet.rs`.
- sinks: binding a socket

### S4 plugins
- paths: `src/plugins/**`, `src/plugin_format.rs`, `src/sums.rs`
- reached by: P4, P5
- input: files in the plugin directories, their output, exit status and children
- invariants:
  - I7 A program or report runs or is read only when root or the agent's user owns it and no one else can
    write it. Enforced:
    `src/plugins/sources.rs`.
  - I8 Output, time and the number of ids are limited. Enforced: `src/plugins/mod.rs` `LIMITS`, `src/plugins/budget.rs`.
- sinks: starting a process, killing processes, growing the history

### S5 reading the machine
- paths: `src/collect/**`
- reached by: P4
- input: process names, mount points, device names, unit names
- invariants:
  - I9 A value that cannot be read is `null`, and no reader ends the agent. Enforced: `src/collect/files.rs`.
- sinks: memory, the API's answers

### S6 history
- paths: `src/history/**`
- reached by: P3, P5
- input: series ids, times and values; files cut short by a power loss
- invariants:
  - I10 The files stay within `limit_bytes`. Enforced: `src/history/store.rs`.
  - I11 A damaged file never ends the agent. Enforced: `src/history/codec.rs`, `src/history/block.rs` `decode`.
- sinks: writing and deleting files in the history's directory

### S7 build and install
- paths: `install.sh`, `scripts/build-release`, `scripts/check-binary`, `scripts/publish-*`, `packaging/**`, `build.rs`, `Cargo.toml`
- reached by: P4
- input: the environment of the build, the modes and owners of the installed files
- invariants:
  - I12 The service has no capability and cannot write outside its state directory. Enforced:
    `packaging/edgegauge.service`.
  - I16 Nothing downloaded is unpacked or run before its signature is checked, and nothing older than what was
    there is taken. Enforced: `install.sh` `get_version`, `packaging/edgegauge-update` `open_bundle`, `install_bundle`.
    The first `install.sh` itself is trusted for coming from GitHub over TLS.
  - I17 What another machine sends to a hub is files with checked names, never a command. Enforced: `packaging/hub.sh`
    `import_hub`, `hand_over_at`.
- sinks: files installed as root

### S9 a hub's machines
- paths: `src/hub.rs`, `src/hub/fetch.rs`
- reached by: an agent of the tailnet that the hub's configuration names, when that machine is taken over
- input: its status, capabilities, history and disks, as JSON
- invariants:
  - I13 An answer is limited in size and time. Enforced: `src/hub/fetch.rs` `MAX_ANSWER_BYTES`, `TIMEOUT`.
  - I14 What a machine says is kept in its own directory, within its own limit, and only with a clock that agrees
    with the hub's. Enforced: `src/hub.rs` `Remote`, `src/config.rs` `is_machine_id`.
  - I15 The hub asks only the addresses of its configuration; a request names a machine, never an address. Enforced:
    `src/server.rs` `other`.
- sinks: the hub's history files, the page

## Global invariants
- G1 The agent never changes the machine's settings or services. Enforced: `packaging/edgegauge.service` `ProtectSystem=`,
  and the absence of any such call in `src/`.
