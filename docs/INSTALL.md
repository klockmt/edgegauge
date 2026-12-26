# Install

For a Linux machine with systemd and Tailscale already connected, x86-64 or ARM64:

```sh
curl -fsSL https://github.com/klockmt/edgegauge/releases/latest/download/install.sh | sudo sh
```

It gets the last version, checks that it is signed by edgegauge's key, installs it, opens port 8470 to
your tailnet only and says the address of the page. It asks nothing: SSH and Tailscale are marked as
essential services, and the rest is in `/etc/edgegauge/config.toml`, to be changed when you like.
If the page does not answer, it takes edgegauge away again.

Put options after `sh -s --`: `--cache 500MB` for a smaller history (from 1MB to 1GB, the default),
`--beta` for the versions being tried out. Before the first finished release there are only those:

```sh
curl -fsSL https://raw.githubusercontent.com/klockmt/edgegauge/beta/install.sh | sudo sh -s -- --beta
```

To read it first: download it, look, and run `DRY_RUN=1 sh install.sh` to see what it would do.

## Commands

The program is `/usr/local/bin/edgegauge`. Where `sudo` does not look there (Oracle Linux), write the
path in full, as the installer does at its end. `DRY_RUN=1` after `sudo` shows what would be done.

| Command | What it does |
|---|---|
| `sudo edgegauge setup --cache 500MB` | changes the most the history takes; a smaller one deletes the oldest data. The rest of your configuration stays |
| `sudo edgegauge update` | gets the newest version, and goes back by itself if it does not work. `--beta` or `--stable` changes which versions it follows from then on |
| `sudo edgegauge remove` | uninstalls it and closes the port; the history and the configuration stay. `--all` deletes them too |

Nothing updates by itself. Several machines at once, from one of yours: [`UPDATE.md`](UPDATE.md).

The firewall is opened with `firewalld` or `ufw`, when one is on. With another one that blocks, the
rule to add is shown and nothing is changed.

Tried in containers with Arch Linux, Debian 12 and 13, Ubuntu 24.04, Fedora 43 and Oracle Linux 10
(`scripts/test-install-systems`). Where `/usr` is read-only, the program goes to
`/var/lib/edgegauge-update/bin`; where `/etc/systemd/system` is too, as in NixOS, it stops.

## A hub

One machine can follow the others and keep a copy of their history: its page then has three lines at
the top right, to change machine, and opens on the hub itself. Install edgegauge on each machine, and
on the one that will be the hub:

```sh
sudo edgegauge hub                              # this machine is the hub
sudo edgegauge device add                       # shows the machines with edgegauge, to choose one
sudo edgegauge device add phone --cache 500MB   # or by its name on the tailnet
sudo edgegauge device list
sudo edgegauge device remove phone              # its copy stays
```

`--cache` here is the most that the hub's copy of that machine takes: 1 GB unless you say otherwise,
and 5 GB for all of them together. The machine's own history has its own limit. The first time, the
hub fetches what a machine recorded in the last 7 days; after an outage, what it missed.

To choose the hub from another machine, one that reaches both by `ssh` with their tailnet names:

```sh
edgegauge hub server      # without sudo: it asks for the passwords there
```

The new hub takes the list and the copies of the one before, which stops being the hub only once the new
one works and keeps its files. Without this command, `sudo edgegauge hub --off` turns the old one off, and
the new one starts with the last 7 days.

The list is `/etc/edgegauge/hub.toml`. Machines can be written by hand in `config.toml` instead, under
`[hub.machines]`; the commands then ask you to move them. A port other than 8470 has to be by hand.

The hub does not remember a machine's last figures over a restart of its own: until the machine
answers again, its page says that nothing is known.

# By hand

What the installer does, step by step. Every command from here on is run as root.

## What is needed

- systemd. The service was tried with 252 to 263. Before 257, `/tmp` of the service is on the disk.
- Tailscale with its own interface, `tailscale0`: not `--tun=userspace-networking`, and not renamed.
- For the daily sums to follow the local day, the time zone files (`/usr/share/zoneinfo`).
- The release binary, built with `scripts/build-release` (ARM64, or `scripts/build-release x86_64`; see [`DEVELOPMENT.md`](DEVELOPMENT.md)).
  It prints where it put it.

## Files

| From this repository | To | Owner, mode | What it is |
|---|---|---|---|
| the built `edgegauge` | `/usr/local/bin/edgegauge` | root, 0755 | agent and page |
| `packaging/edgegauge.service` | `/etc/systemd/system/edgegauge.service` | root, 0644 | the sandboxed service |
| `packaging/sysusers.d/edgegauge.conf` | `/etc/sysusers.d/edgegauge.conf` | root, 0644 | its user |
| `packaging/tmpfiles.d/edgegauge.conf` | `/etc/tmpfiles.d/edgegauge.conf` | root, 0644 | `/run/edgegauge/metrics.d` |
| `config/edgegauge.example.toml` (a phone: `config/phone.toml`) | `/etc/edgegauge/config.toml` | root, 0644 | the configuration; required |

The agent makes `/var/lib/edgegauge` itself, for the history. Plugins are optional: see
[`PLUGINS.md`](PLUGINS.md).

## Install

From a copy of the repository, with the binary at `./edgegauge`:

```sh
install -m 755 edgegauge /usr/local/bin/edgegauge
install -D -m 644 packaging/edgegauge.service /etc/systemd/system/edgegauge.service
install -D -m 644 packaging/sysusers.d/edgegauge.conf /etc/sysusers.d/edgegauge.conf
install -D -m 644 packaging/tmpfiles.d/edgegauge.conf /etc/tmpfiles.d/edgegauge.conf
install -D -m 644 config/edgegauge.example.toml /etc/edgegauge/config.toml
systemd-sysusers edgegauge.conf
systemd-tmpfiles --create edgegauge.conf
systemctl daemon-reload
systemctl enable --now edgegauge
```

Then edit `/etc/edgegauge/config.toml` (essential services, at least) and `systemctl restart edgegauge`.

### Firewall

The agent listens on the tailnet's addresses only, and its service drops every packet that does not
come from the tailnet or from the machine itself. A firewall on the machine must still let the
tailnet in to port 8470. With `firewalld` (Oracle Linux), in the default zone, without moving any
interface, so that what already works over the tailnet, SSH included, stays as it is:

```sh
for where in "" --permanent; do    # now, and after the next start
  firewall-cmd $where --add-rich-rule='rule family="ipv4" source address="100.64.0.0/10" port port="8470" protocol="tcp" accept'
  firewall-cmd $where --add-rich-rule='rule family="ipv6" source address="fd7a:115c:a1e0::/48" port port="8470" protocol="tcp" accept'
done
```

Not with `firewall-cmd --reload`: it can drop the rules Podman made, and with them the containers' network.

SELinux stays enforcing: files put in place with `install`, as above, get the right labels, and the
service needs no policy of its own. It runs as `unconfined_service_t`: what confines it is the
sandbox of its unit, not SELinux.

## Check

```sh
systemctl status edgegauge
journalctl -u edgegauge                      # one "listening" line per tailnet address
curl -s "http://$(tailscale ip -4):8470/healthz"
curl -s "http://$(tailscale ip -4):8470/api/v1/status"
```

Then open `http://<machine name>:8470` from another machine of the tailnet. In the status:

| If | Then |
|---|---|
| `failed_services` is `null`, or `clock_synchronised` is `null` | the agent cannot use D-Bus. Is the user there (`id edgegauge`)? |
| `clock_synchronised` is `false` | nothing is written to the history until the clock is set from the network |
| the page does not load from another machine | the firewall, above |

Check once that the kernel enforces the address filter. This must print nothing:

```sh
journalctl -b | grep 'configures an IP firewall'
```

If it prints the warning, the filter is not applied (`CONFIG_CGROUP_BPF` missing). The agent still
takes connections only from Tailscale's interface and from this machine, but a plugin could then
reach any address.

## Update

Several machines at once, signed and with a way back by itself: [`UPDATE.md`](UPDATE.md). By hand, on
one: keep the old binary, put the new one in its place and restart. The history stays.

```sh
cp /usr/local/bin/edgegauge /usr/local/bin/edgegauge.previous
install -m 755 edgegauge /usr/local/bin/edgegauge
systemctl restart edgegauge
```

Compare the files of `packaging/` with the installed ones. When one changed, install it as above,
then `systemctl daemon-reload` and restart.

## Go back

```sh
install -m 755 /usr/local/bin/edgegauge.previous /usr/local/bin/edgegauge
systemctl restart edgegauge
```

An older agent never changes history files written by a newer format: it leaves them and starts its
own ([`HISTORY.md`](HISTORY.md)).

## Remove

```sh
systemctl disable --now edgegauge
rm /etc/systemd/system/edgegauge.service /etc/sysusers.d/edgegauge.conf /etc/tmpfiles.d/edgegauge.conf
rm -f /usr/local/bin/edgegauge /usr/local/bin/edgegauge.previous
rm -r /etc/edgegauge
systemctl daemon-reload
userdel edgegauge
rm -r /run/edgegauge
```

Plugins in `/usr/lib/edgegauge/` and the two firewall rules (`--remove-rich-rule`) are yours to
remove. The history is what is left: `rm -r /var/lib/private/edgegauge /var/lib/edgegauge` deletes it
for good.

## A package, for an immutable system

A system whose `/usr` comes in an image ships the same files inside it: the binary as
`/usr/bin/edgegauge`, the unit in `/usr/lib/systemd/system/`, the two others in
`/usr/lib/sysusers.d/` and `/usr/lib/tmpfiles.d/`, and the configuration at
`/etc/edgegauge/config.toml`. The package must also:

- have the user in `/etc/passwd` before the service starts: `systemd-sysusers` when the image is
  built, or at boot;
- enable the service (a preset or the `multi-user.target.wants` link);
- leave the history, in `/var`, outside the image.

A privileged unit that writes reports to `metrics.d` before `multi-user.target` orders itself
`After=systemd-tmpfiles-setup.service`.

## If something is different

- **Another port**: `port` under `[server]`, the firewall rules with it.
- **The port is taken**: the agent goes on sampling, logs `listen on <address>: …` once
  (`listen_failed`) and tries again every 5 s.
- **The machine is renamed**: restart the service; the sandbox keeps the name it started with.
- **A plugin asks another machine**: the service reaches the tailnet and this machine only. Use a
  writer for `metrics.d` instead of widening the filter.
- **A plugin that compiles code while it runs** (Node and other JIT runtimes): the sandbox forbids
  memory that is written and then executed.
