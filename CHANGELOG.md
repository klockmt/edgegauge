# Changelog

All notable changes to this project are written here, in the form of
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). Versions follow [SemVer](https://semver.org/).

## [Unreleased]

### Added

- The `edgegauge.plugin/v1` format, with daily sums a plugin declares.
- The series ids of the history.
- The types of the API: status, history and capabilities.
- History queries by period or by range, with strict checking.
- An optional TOML configuration file, with an example in `config/`.
- Empty places for reading the machine, judging its state, the history file and the plugins.
- The figures of a sample under their series ids.
- Daily sums of plugin figures: energy and time above a limit, per local day.
- JSON Schemas of the API and the plugin format in `schema/`, written by `edgegauge schema`.
- The server: the API and the embedded page, `GET` and `HEAD` only, for names no
  site on the internet can have.
- The agent samples every 10 s, keeps the latest figures and answers the server from them.
- Made-up figures of every situation in `fixtures/`.
- Answers from the fixtures, for building the page without a machine.
- `edgegauge serve`: loopback by default, never a wildcard address, the history flushed on SIGTERM.
- A guide for development, with who owns which file, in `docs/DEVELOPMENT.md`.
- The plugin schema states the id and `ttl_s` limits the agent checks.
- Daily sums are read from the history once and then follow each sample, not read again every 10 s.
- `--help` after any command prints the usage; `schema --help` no longer writes a `--help` directory.
- In the demo each curve ends at the figure of the chosen state.
- The check runs the page's tests with `node --test`; `web/tests/` is not embedded in the binary.
- CPU usage, per core too, load and each core's frequency.
- Memory and swap.
- Host name, system, kernel, architecture, uptime and whether the machine is a phone.
- Temperatures of the thermal zones and hwmon sensors, and the CPU's temperature.
- Mounted disks, one per device, with the size as `df` counts it and the read and write speed;
  full read-only images are left out.
- Physical network interfaces and their speed, the one with the default route first.
- The busiest processes, by their program name; command lines are never read.
- Failed systemd units, a service stuck in a restart loop among them, read over D-Bus.
- Whether the clock is synchronised, read without root.
- What is wrong with the machine: full disks, low memory, failed services and what plugins report,
  worst first. A problem is kept for 30 s, so a value around its limit does not flicker.
- The page: whether all is well as a sentence, the problems, CPU, memory, network, disk and temperature with charts of the history, and details on demand. English and Portuguese, dark or light, made for a phone.
- Reports in `metrics.d`, valid for their `ttl_s`, read only from files nobody but root and the agent can write.
- Exec plugins: the executables of `plugins.d` run at each sample, together, each in its own process group, for at most 3 s and 64 KiB of output.
- A guide for writing plugins, in `docs/PLUGINS.md`.
- The history is kept on disk: four levels up to the configured limit, safe from power cuts.
- Speeds on the page take the unit that fits them, from kbit/s and kB/s, and keep it through short pauses.
- The temperatures on the page show the hottest sensor of each kind; the other sensors are folded.
- The demo has a disk history, so it shows the disk chart.
- An NVMe drive is shown with its `Composite` temperature, not with a hotter sensor of it.
- On the AMD processors that shift `Tctl` above the die, the CPU temperature is now `Tdie`.
- The air temperature a battery gauge reports is no longer shown as the battery's.
- Drive and memory temperatures are asked of the device at most every 9 s, not every second.
- The status answers at once while the history writes to the disk or answers a long query.
- History charts stay empty where nothing was recorded: before the first start and while the agent was stopped.
- A battery or charger temperature is told by the type of its power supply and listed once; a sensor
  is no longer taken for one because of its name.
- The Wi-Fi chip of a Qualcomm phone is asked its temperature at most every 9 s.
- A plugin's booleans are kept in the history, as 0 and 1 under `plugin.<id>.<item>`.
- A plugin's time above a limit can count only while one of its booleans is true: `while` in `daily_time_above`.
- `serve --address tailnet` listens on the addresses of `tailscale0`, IPv4 and IPv6, waits for them,
  follows them when they change and never listens anywhere else; sampling starts without them.
- A sandboxed systemd service, with its user (`sysusers.d`) and `/run/edgegauge/metrics.d`
  (`tmpfiles.d`), in `packaging/`, and the configuration of a phone in `config/phone.toml`.
- `scripts/build-release`: the static ARM64 release binary, the same bytes from any checkout and
  with no path of the build machine in it.
- How to install, check, update, go back and remove, in `docs/INSTALL.md`.
- `scripts/test-service` and `scripts/test-service-vm` run the service in containers and in a
  virtual machine, without root; the first also attacks it at full load under the unit's limits.
- The page is set in JetBrains Mono, the font of the owner's terminal, bundled in regular and bold.
- CPU, memory and disk on the page give their figures as rows of name and value, not as sentences.
- The page looks like the owner's terminal: black, white and red, flat square blocks, and a coloured
  bar on the left of what needs attention.
- The charts are panels of lit lamps: green, or in the colour of the problem.
- On the network's chart what is sent hangs from the middle, mirroring what is received.
- A disk's chart shows what is read and written, in the style of the network's, and no longer how full it
  was; how full it is stays as a figure and a gauge.
- The charts have marks to read them by: 20, 40, 60 and 80 for percent and °C, 0 for the network.
- The page no longer shows the CPU's load averages; the API still gives them.
- The cores come right after the CPU on the page.
- Of the disks the page shows `/`, and another one only while it asks for attention. All disks and
  partitions, as `lsblk` lists them, open below it; `GET /api/v1/block-devices` gives them.
- On a phone the blocks keep a margin from the sides of the screen.
- A pixel by the age of the figures is green while the page gets answers and red when they stop.
- The shortest period of the history and its charts is 10 minutes, no longer 15 (`period=10min`).
- The page appears softly when it opens and moves with its changes: charts, gauges, folds and the
  chosen period. It stays still for a person who asked for less motion.
- Choosing another period zooms the charts through time, away from now for a longer one and closer for
  a shorter one.
- Another period opens without a dark moment: the page asks for the other periods ahead, and keeps
  the charts it has until the new ones are there.
- `scripts/build-release x86_64` builds the static binary for PCs and servers too.
- An updater, `packaging/edgegauge-update`: it accepts only a version signed by your key, checks
  that the agent answers after the change, and puts the version from before back when it does not.
- `scripts/publish-update beta|main`: one machine builds and signs what is on GitHub and updates the
  others over the tailnet. See `docs/UPDATE.md`.
- GitHub tests every push and builds the two static binaries, with a proof of the commit they come
  from. `scripts/publish-update` checks it and signs those; `BUILD_HERE=1` builds on your machine.
- `rust-toolchain.toml` sets one Rust version for every build.
- A hub: an agent with `[hub.machines]` in its configuration follows other machines, keeps a copy of
  their history and shows them all on its page, behind the three lines at the top right. A machine
  that does not answer keeps its last figures there, with their age (`docs/INSTALL.md`).
- A machine that does not report the frequency of its cores says so once, with no empty column.
- A hub also reads its machines from `hub.toml` beside the configuration, each with its own `limit_bytes`.
- One command installs a signed version: `install.sh`. Then `edgegauge setup`, `update` and `remove` keep it,
  with the port open to the tailnet in `firewalld` or `ufw`, and `--beta` or `--stable` versions.
- `edgegauge hub` and `edgegauge device add|remove|list` make a hub and its list; from another machine,
  `edgegauge hub <machine>` moves the hub with its copies. The copies take at most 5 GB together.
- `scripts/publish-release` puts the version your devices run on GitHub Releases.
- An update brings the keys accepted from then on, so that a spare key reaches the devices.

### Security

- A connection is held to limits: 24 at once, 8 from one address, 10 s for a request to arrive, idle
  ones included, and about two minutes at most, so that one device cannot use up the agent's
  descriptors or keep the page out with requests it never finishes or answers it never reads.
- A history request takes at most 1000 points (before: 10000) and names each series once, which
  keeps an answer near 1 MB.
- History requests are answered one at a time, so that many of them do not add up in memory and the
  sample waits behind one at most.
- Each connection's send buffer is 64 KiB: the kernel grew it to 2.5 MB, so answers left unread
  filled the service's memory.
- The service no longer sees tailscaled's socket, and a crash of it leaves no core dump.
- An adapter named after its MAC address (`enx001122334455`) is shown as `enx`, in the interfaces
  and in a temperature sensor named after it, so that no MAC address reaches the API or the page.
  The network's history is not affected: its series carry no interface name.
- A filesystem that a user mounted with FUSE is not listed or measured: its program could name any
  device as its source, and stop the agent by never answering about its size.
- The history takes 64 mounts while the agent runs, as it already limits what plugins may name:
  mounts under ever new names pushed out the other figures and filled the memory.
- A mount or sensor whose name the history's files could not give back is not recorded, and a file
  with a name this version cannot read is not continued: after a restart another series could get
  the same number, and their figures were mixed.
- Figures that come and go at every sample no longer fill the memory: a series gives at most 16
  points to one stretch of a coarser level, and a level that holds many is written early.
- What a plugin leaves in the place of a history file, such as a pipe or a file larger than the
  memory, no longer stops the agent, now or at its next start.
- A process that a plugin leaves behind is ended also when its name is not valid UTF-8.
- The service takes connections only from Tailscale's interface and from the machine itself. Before,
  a neighbour on the LAN could route to the tailnet's address where the kernel does not apply the
  unit's address filter, or when it had an address of the same range (`100.64.0.0/10`).
- The connections a machine makes to its own agent share one limit, whatever address they come from.
- A plugin's link is refused when somebody else can write to any directory on its way, not only the
  target's, and what is run is the file that was checked.
- A plugin that changes what its sums refer to at every sample no longer has the whole day read from
  the disk each time: a changed sum is read anew at most every 5 minutes.
- The service: it starts again also after a clean end that nobody asked for, as a plugin can send it
  SIGTERM; it uses no swap; `/tmp` counts in its memory instead of filling the disk (systemd 257 or
  later); and other services go first at the disk.

### Fixed

- Many changes of version in a row no longer leave edgegauge off: systemd refuses the sixth start in 10 s.
- A touch or a click on the page leaves no blue ring; the keyboard still gets one.
- The page opens by the machine's name in the tailnet when it is not the kernel's host name.
- A history request while plugins held all the service's tasks ended the agent: the thread that
  reads the files is now made at start and kept.
- A port taken by another program no longer ends the agent, and with it the sampling: it is said
  once and tried again every 5 s.
- While the clock is not synchronised, `timedated` is asked once a minute and no longer at every
  sample, which kept it running for good.
- A plugin report holds at most 128 items and 16 sums, and no text over 200 characters.
- A plugin that keeps naming new figures is reported as failed: 256 ids per plugin, 32 its own and 1024 shared by all, while the agent runs.
- What a plugin leaves outside its process group (`setsid`) is ended after the sample and logged.
