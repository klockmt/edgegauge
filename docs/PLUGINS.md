# Writing a plugin

A plugin adds figures the core does not know: a battery, a boot slot, a backup. It is any program,
in any language, that produces one JSON **report**. It can live in its own repository.

The report reaches the agent through one of two channels:

| Channel | The plugin | Use it when |
|---|---|---|
| Exec: `/usr/lib/edgegauge/plugins.d/` | is run by the agent every 10 s and prints the report | an unprivileged user can read the figures (the default choice) |
| File: `/run/edgegauge/metrics.d/*.json` | is run by you, and writes the report to a file | reading needs root or anything else the [sandbox](#the-sandbox) denies, the reading is slow, or a daemon of yours already has the figures |

Both directories can be changed in the agent's configuration:

```toml
[plugins]
exec_dirs = ["/usr/lib/edgegauge/plugins.d"]
metrics_dirs = ["/run/edgegauge/metrics.d"]
```

## The report

A complete example, with every kind of value and both kinds of sum. The full contract is
[`schema/plugin.json`](../schema/plugin.json).

```json
{
  "schema": "edgegauge.plugin/v1",
  "id": "example",
  "title": { "en": "Example", "pt-BR": "Exemplo" },
  "ttl_s": 3600,
  "items": [
    {
      "id": "power",
      "label": { "en": "Power", "pt-BR": "Potência" },
      "value": { "type": "number", "number": 2.9, "unit": "w" },
      "state": "ok"
    },
    {
      "id": "temperature",
      "label": { "en": "Temperature", "pt-BR": "Temperatura" },
      "value": { "type": "number", "number": 46, "unit": "c" },
      "state": "attention"
    },
    {
      "id": "temperature_limit",
      "label": { "en": "Temperature limit", "pt-BR": "Limite de temperatura" },
      "value": { "type": "number", "number": 45, "unit": "c" },
      "state": "ok"
    },
    {
      "id": "charging",
      "label": { "en": "Charging", "pt-BR": "Carregando" },
      "value": { "type": "boolean", "boolean": true },
      "state": "ok"
    },
    {
      "id": "slot",
      "label": { "en": "Boot slot", "pt-BR": "Slot de boot" },
      "value": { "type": "text", "text": { "en": "A", "pt-BR": "A" } },
      "state": "ok"
    },
    {
      "id": "cycles",
      "label": { "en": "Cycles", "pt-BR": "Ciclos" },
      "value": null,
      "state": "ok"
    }
  ],
  "sums": [
    {
      "kind": "daily_energy",
      "id": "energy_today",
      "label": { "en": "Energy today", "pt-BR": "Energia hoje" },
      "power": "power"
    },
    {
      "kind": "daily_time_above",
      "id": "hot_today",
      "label": { "en": "Too hot while charging today", "pt-BR": "Quente demais carregando hoje" },
      "item": "temperature",
      "limit": "temperature_limit",
      "while": "charging"
    }
  ]
}
```

- The output is one JSON object and nothing else, in UTF-8. Unknown fields are refused.
- `id` of the report: `[a-z0-9_-]`, 1 to 64 characters. It names your figures in the history, so
  choose it once.
- `id` of an item or a sum: `[a-z0-9_]`, 1 to 64 characters, each used once in the report.
- `title` and `label` need both `en` and `pt-BR`. A title, a label or a text is at most 200
  characters.
- At most 128 items and 16 sums. A report over any of these limits is refused whole, never cut.
- While it runs, the agent takes a limited number of different item and sum ids, as each is a
  series of the history and its space is shared: at most 256 from one plugin. 32 of them are the
  plugin's own, and beyond those all plugins share 1024. At most 48 plugin ids may name figures.
  A report that would go over is refused whole; reports that use only ids already taken still
  pass. So keep ids fixed: never build one from a time, a counter or a process id. Restarting the
  agent starts the count again.
- `value` is `null` when the figure cannot be read. Never put an estimate or a 0 in its place.
- Units: `count`, `pct`, `bytes`, `bytes_per_s`, `s`, `ms`, `c`, `mhz`, `v`, `a`, `w`, `wh`.
- `state` is `ok`, `attention` or `problem`. You decide it: only the plugin knows the device's
  limits. `attention` shows on the page; `problem` also marks the machine.
- `ttl_s` is required in a file and ignored for an exec plugin.

### Daily sums

A plugin keeps no state. It declares what to add up, and the agent does it from its history, for
the current local day. Each result shows up as one more item of the plugin.

| `kind` | Result | Needs |
|---|---|---|
| `daily_energy` | energy in Wh | `power`: the `id` of an item with unit `w` |
| `daily_time_above` | seconds spent above the limit | `item` and `limit`: the `id`s of two items with the same unit; the limit is an item too. Optionally `while`: the `id` of a boolean item |

The result is `null` while there is no history or the clock is not synchronised. Only measured time
counts: across a gap a sample stands for one interval, so a day with holes adds up to less.

A sum that names other items than before is read anew at most every 5 minutes, and is `null` until
then.

With `while`, only the moments at which that boolean item is `true` count. Above the limit is not
always worth counting: a battery resting at 82 % with a limit of 80 % is fine, one still charging
there is not.

| The `while` item at a moment | That moment |
|---|---|
| `true` | counts, when the item is above its limit |
| `false` | measured, and adds 0 s: a day without charging reads 0 s |
| `null` | not recorded, as when the limit is `null`: a day on which it was never read has no result |

The report is refused when `while` names no item, or an item that is not a boolean (one whose value
is `null` passes). `daily_energy` takes no `while`: to add up energy only at some moments, report a
power item that is 0 W at the others, which is a figure of its own.

### History

Number items are kept in the history, and boolean ones as 0 and 1, under
`plugin.<report id>.<item id>`; texts are not. So `/api/v1/history?series=plugin.battery.charging`
answers for each point the share of its time the item was true (`mean`), and in `min` and `max`
whether it was ever false or true.

## Exec channel

An exec plugin prints its report and exits with status 0. This one reads a battery:

```sh
#!/bin/sh
# Install as /usr/lib/edgegauge/plugins.d/battery, mode 0755, owned by root.
set -eu
# The agent sets no BATTERY_DIR: it is there to try the plugin by hand.
dir=${BATTERY_DIR:-/sys/class/power_supply/battery}

# A figure that cannot be read is null, never guessed.
percent=null state=ok power=null limit=null charging=null
if value=$(cat "$dir/capacity" 2>/dev/null); then
	percent="{\"type\":\"number\",\"number\":$value,\"unit\":\"pct\"}"
	if [ "$value" -lt 15 ]; then state=attention; fi
fi
if value=$(cat "$dir/power_now" 2>/dev/null); then
	watts=$(echo "$value" | awk '{ printf "%.3f", $1 / 1000000 }')
	power="{\"type\":\"number\",\"number\":$watts,\"unit\":\"w\"}"
fi
if value=$(cat "$dir/charge_control_end_threshold" 2>/dev/null); then
	limit="{\"type\":\"number\",\"number\":$value,\"unit\":\"pct\"}"
fi
if value=$(cat "$dir/status" 2>/dev/null); then
	flag=false
	if [ "$value" = Charging ]; then flag=true; fi
	charging="{\"type\":\"boolean\",\"boolean\":$flag}"
fi

cat <<EOF
{
  "schema": "edgegauge.plugin/v1",
  "id": "battery",
  "title": { "en": "Battery", "pt-BR": "Bateria" },
  "items": [
    { "id": "percent", "label": { "en": "Charge", "pt-BR": "Carga" },
      "value": $percent, "state": "$state" },
    { "id": "power", "label": { "en": "Power", "pt-BR": "Potência" },
      "value": $power, "state": "ok" },
    { "id": "limit", "label": { "en": "Charge limit", "pt-BR": "Limite de carga" },
      "value": $limit, "state": "ok" },
    { "id": "charging", "label": { "en": "Charging", "pt-BR": "Carregando" },
      "value": $charging, "state": "ok" }
  ],
  "sums": [
    { "kind": "daily_energy", "id": "energy_today",
      "label": { "en": "Energy today", "pt-BR": "Energia hoje" }, "power": "power" },
    { "kind": "daily_time_above", "id": "over_limit_today",
      "label": { "en": "Charging past the limit", "pt-BR": "Carregando acima do limite" },
      "item": "percent", "limit": "limit", "while": "charging" }
  ]
}
EOF
```

A script needs its `#!` line. A plugin that builds JSON from text it did not write (a file name, a
device's label) should use a JSON library or `jq`, not string pasting.

### Which files run

Every executable file directly in the directory, in the order of their names; a `10-` prefix sets
the order on the page. Exec plugins come before files.

Skipped without a word: subdirectories, files without an execute bit, names starting with `.` or
`#` (temporary and swap files), and editors' and package managers' leftovers (`~`, `.bak`,
`.orig`, `.old`, `.new`, `.tmp`, `.swp`, `.apk-new`, `.rpmnew`, `.rpmsave`, `.dpkg-new`,
`.dpkg-old`, `.dpkg-dist`, `.pacnew`, `.pacsave`). A leftover keeps its execute bit, and would run
an old version beside the new one.

Refused with a log line, because someone else could write what would run:

- a file or directory that its group or others can write to (an ACL that grants writing counts);
- one owned by neither root nor the user the agent runs as;
- a symbolic link whose target, or any directory on the way to it, fails these rules, or that leads
  nowhere. A directory above the target's may be a sticky one, such as `/tmp`. Links that pass are
  followed, so a package may link into its own directory; the program is started by the target's
  path, so its `$0` is not the link's name;
- anything that is not a regular file.

The directories above the configured one are not checked: keep them writable by root only, as
`/usr` and `/run` are. At most 32 plugins are read, both channels together.

### How it runs

- No arguments, no standard input (`/dev/null`), working directory `/`.
- The environment holds only `PATH=/usr/sbin:/usr/bin:/sbin:/bin` and `LC_ALL=C.UTF-8` (a shell
  adds a few of its own). No `HOME`, no `USER`.
- In a process group of its own. When the plugin ends, everything still in that group is killed.
  A process that has left the group (`setsid`, a daemon) is out of that kill's reach: the agent
  ends it once the sample's runs are over, and logs `plugin_left_process` with the program's
  name. It cannot tell which plugin it came from.
- All plugins run at the same time.

| Limit | Value | Past it |
|---|---|---|
| Time until it has exited and its output is read | 3 s | the group is killed: `timeout` |
| Standard output | 65536 bytes | the group is killed: `output_too_large` |
| Standard error | first 4096 bytes kept | the rest is thrown away |
| Exit status | 0 | `exit_status`, whatever was printed |

Do not use `setsid` or daemonise: what does is killed all the same, and while it holds the output
open the run counts as a `timeout`. A plugin that cannot be killed
(stuck in the kernel, reading a dead device) is not started again until it has ended.

Standard error goes to the agent's log only when a run fails, cut to one short line. It never
reaches the API.

## File channel

Write the report to a file whose name ends in `.json` in the metrics directory. The agent reads it
at every sample. The same rules about ownership, permissions and links apply, and the same
65536 bytes.

- **Readable by the agent.** It runs as another user: give the file mode 0644. `mktemp` creates
  files with 0600.
- **Replaced atomically.** Write a temporary file in the same directory, its name starting with
  `.`, then `mv` it over the report. A file rewritten in place can be read half done.
- **`ttl_s`** says for how many seconds the report holds, counted from the file's modification
  time. Older than that, it is `stale`. Use about three times the period you write it at.
- **Wrong clocks.** The distance between the modification time and now is what counts, in either
  direction: a file dated in the future is as stale as one dated in the past. After a clock jumps
  (a phone that boots with the wrong date) a report may show as `stale` until it is written again.
- `/run` is empty after a boot. An installed edgegauge makes the directory again at every boot
  (`tmpfiles.d`, see [`INSTALL.md`](INSTALL.md)), owned by root: a unit of yours that runs early in
  the boot orders itself `After=systemd-tmpfiles-setup.service`. A directory that does not exist is
  simply ignored.

This example reports the size of the journal. Root runs it from a timer.

`/usr/local/libexec/journal-report`, mode 0755:

```sh
#!/bin/sh
set -eu
umask 022
dir=${METRICS_DIR:-/run/edgegauge/metrics.d}
mkdir -p "$dir"
# In the same directory, so that mv replaces the report in one step; hidden, so never read.
tmp=$(mktemp "$dir/.journal.XXXXXX")
trap 'rm -f "$tmp"' EXIT

size=null
kib=$(du -sk /var/log/journal 2>/dev/null | cut -f1)
if [ -n "$kib" ]; then
	size="{\"type\":\"number\",\"number\":$((kib * 1024)),\"unit\":\"bytes\"}"
fi

cat >"$tmp" <<EOF
{
  "schema": "edgegauge.plugin/v1",
  "id": "journal",
  "title": { "en": "Journal", "pt-BR": "Journal" },
  "ttl_s": 90,
  "items": [
    { "id": "size", "label": { "en": "Size on disk", "pt-BR": "Tamanho em disco" },
      "value": $size, "state": "ok" }
  ]
}
EOF
# mktemp made it readable by root only.
chmod 644 "$tmp"
mv "$tmp" "$dir/journal.json"
```

`/etc/systemd/system/journal-report.service`:

```ini
[Unit]
Description=Write the journal's size for edgegauge

[Service]
Type=oneshot
ExecStart=/usr/local/libexec/journal-report
# Or each run adds three lines to the journal: "Starting", "Deactivated", "Finished".
LogLevelMax=notice
```

`/etc/systemd/system/journal-report.timer`:

```ini
[Unit]
Description=Write the journal's size for edgegauge every 30 s

[Timer]
OnBootSec=10s
OnUnitActiveSec=30s
# By default a timer may be 1 min late, longer than this report holds.
AccuracySec=5s

[Install]
WantedBy=timers.target
```

```sh
systemctl daemon-reload
systemctl enable --now journal-report.timer
```

## When a plugin fails

The plugin stays in the answer, with no items and the reason in `failure`:

| `failure` | Meaning |
|---|---|
| `timeout` | an exec plugin did not finish in time |
| `exit_status` | it could not be started, ended with an error or was killed by a signal |
| `output_too_large` | more than 65536 bytes, printed or in a file |
| `invalid` | not a report that follows the rules above; a file without `ttl_s` or one the agent may not open |
| `stale` | a file older than its `ttl_s` |

- A failed plugin is listed under the id it last reported. If it never reported one, under its
  file name without the extension, in lower case, other characters turned into `_`.
- The first id a file reports is kept while the file is there. A different one is `invalid` until
  the file is removed for a sample or the agent restarts.
- Two plugins with one id: the first in order is shown, the other is left out and logged.
- A plugin that leaves the directory disappears from the answer.

The log has one line when a plugin's trouble starts, not one per sample (`plugin_failed`,
`plugin_refused` or `plugin_duplicate`), and one when that plugin works again
(`plugin_recovered`). A plugin or a refused directory that is removed or set right simply stops
being mentioned. `plugin_left_process` also has one line when it starts, and names no plugin.

```sh
journalctl -u edgegauge | grep plugin_
```

## Trying a plugin by hand

Save the battery plugin above as `battery`. First run it alone, with the environment the agent
gives it, then with a made-up battery:

```sh
env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin LC_ALL=C.UTF-8 ./battery </dev/null

fake=$(mktemp -d)
echo 82 >"$fake/capacity"
echo 2900000 >"$fake/power_now"
echo 80 >"$fake/charge_control_end_threshold"
echo 'Not charging' >"$fake/status"
BATTERY_DIR=$fake ./battery
```

Then let the agent read it, from directories of your own, and watch the sum: the made-up battery is
above its limit, first resting, then charging. The agent accepts your files because it runs as you;
`umask 022` keeps your group from writing to them. It gives a plugin a clean environment, so a small
wrapper points this one at the made-up battery.

```sh
umask 022
try=$(mktemp -d)
mkdir "$try/plugins.d" "$try/metrics.d" "$try/history"
cp battery "$try/battery"
printf '#!/bin/sh\nBATTERY_DIR=%s exec %s\n' "$fake" "$try/battery" >"$try/plugins.d/battery"
chmod 755 "$try/battery" "$try/plugins.d/battery"
cat >"$try/agent.toml" <<EOF
[server]
port = 8471
[history]
dir = "$try/history"
[plugins]
exec_dirs = ["$try/plugins.d"]
metrics_dirs = ["$try/metrics.d"]
EOF
edgegauge serve --config "$try/agent.toml" &
over() {
	curl -s http://127.0.0.1:8471/api/v1/status |
		jq '.plugins[0].items[] | select(.id == "over_limit_today").value.number'
}
sleep 25
over # 0.0: above the limit, but not charging
echo Charging >"$fake/status"
sleep 30
over # 30.0: only the time spent charging
kill %1
```

The sum is `null` instead where the machine's clock is not synchronised.

To try the file channel the same way, run your writer with its output pointed at
`$try/metrics.d` (`METRICS_DIR=$try/metrics.d ./journal-report`).

## The sandbox

The agent runs as a sandboxed systemd service
([`packaging/edgegauge.service`](../packaging/edgegauge.service)), and every exec plugin inherits
its sandbox. A plugin there:

- runs as the user `edgegauge`, with no privileges; it cannot gain any (`sudo` and setuid programs
  do not work);
- cannot read what only root or a group may read: most logs, the journal, other users' files;
- has no devices: `/dev` holds only `null`, `zero`, `random` and the like, so no watchdog and no
  block device;
- sees the file system read-only, with a `/tmp` of its own and home directories not writable.
  That `/tmp` is in the service's memory: keep little there. The plugin is the same user as the
  agent, so it could change the history or stop the agent: install only programs you trust;
- reaches this machine (`127.0.0.1`, `::1`) and the tailnet, and no other address; a name resolves
  only through a resolver on this machine or in the tailnet;
- does not see `/run/tailscale`, so the `tailscale` command has no answer there;
- cannot run code it compiles while running (Node and other JIT runtimes), and gets "operation not
  permitted" from calls that change users, owners, mounts or priorities;
- shares the service's limits with the agent: 128 MB of memory, 128 tasks, half a core. A plugin
  killed for memory fails alone.

So use the file channel for anything that needs root: a small unit of your own, with just the
rights it needs, writes the report, and the agent only reads it. Do not widen the agent's sandbox
for a plugin.

### Which is cheaper

Per run, with one small plugin, on an x86_64 PC (a phone is slower; it was not measured there):

| What | CPU |
|---|---|
| Exec plugin, a shell script printing a report, started by the agent | about 2.5 ms |
| The agent reading one file of `metrics.d` | about 0.02 ms |
| systemd starting a timer's `oneshot` unit, before the script itself (measured in a container) | about 30 ms |

So the file channel only saves when the writer costs next to nothing: a daemon that is already
running. A timer that starts a unit for every report costs more than the exec plugin it replaces.
Use it for what an exec plugin cannot read, and no more often than needed.
