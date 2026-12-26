# Update your devices from one of them

GitHub builds and tests every push. One machine of yours, the master, takes what it built from `beta`
or `main`, signs it and puts it on each of your devices over the tailnet. For a single machine, `sudo edgegauge update` is enough ([`INSTALL.md`](INSTALL.md#commands)).

```sh
scripts/publish-update beta             # every device in the list
scripts/publish-update main server      # one device; main is for finished releases
```

It shows the commits that are new since the last time and waits for your `y`. Then it
downloads the binaries, asks for the key's passphrase once and for each device's `sudo` password.
`DRY_RUN=1` before the command shows what it would do.

## Where the binaries come from

[`build.yml`](../.github/workflows/build.yml) builds them on GitHub. The master accepts them only with
GitHub's proof (an attestation) that this workflow made them from this branch and this commit. Your
key is never on GitHub, so nothing there can install on your devices without you.

The proof says who built a binary, not that the builder was honest. To trust only your machine:

```sh
BUILD_HERE=1 scripts/publish-update beta
```

Both ways print the binaries' sha256 and use the Rust version in `rust-toolchain.toml`, so the same
commit gives the same sums; `scripts/build-release` gives them without installing anything.

## What each device does

1. It copies the version to where only root writes and checks the signature. Without a signature of
   your key, or with a version older than one it had, it changes nothing.
2. It puts the binary and the service's unit in place and restarts edgegauge. The configuration, the
   plugins and the history stay as they are.
3. It waits for the new binary to give the page and the figures at the tailnet address, and to be the
   same process 20 s later. If not, it puts the files from before back and restarts.

No service listens for updates and nothing runs as root by itself: an update happens when you run the
command. A plugin runs as the agent's user, so a hostile one could end the agent during the check
and have the old version put back. Losing the connection in the middle does not stop the check. Losing power does: the
device then starts with the new version, unchecked.

| Where | What |
|---|---|
| `/usr/local/bin/edgegauge` | the binary |
| `/var/lib/edgegauge-update/bin/edgegauge` | the binary instead, when `/usr` is read-only |
| `/etc/systemd/system/edgegauge.service` | the unit; with a read-only `/usr`, also `edgegauge.service.d/50-edgegauge-update.conf`, which has systemd look in `/var` first |
| `/var/lib/edgegauge-update/` | the updater, the keys it accepts (`signers`) and the version from before |

## Go back

On the device, as root; the same command again goes forth:

```sh
/var/lib/edgegauge-update/edgegauge-update back
```

To the version that came in a system image, whatever was installed over it:

```sh
rm -rf /var/lib/edgegauge-update/bin /etc/systemd/system/edgegauge.service \
  /usr/local/bin/edgegauge /etc/systemd/system/edgegauge.service.d/50-edgegauge-update.conf /var/lib/edgegauge-update/release
systemctl daemon-reload && systemctl restart edgegauge
```

Do this too after a new image with a newer edgegauge: what is in `/var` hides the image's.

## Set up the master

It needs this repository, `gh` signed in to GitHub, and `ssh` to the devices by key. `BUILD_HERE=1` also
needs Rust from `rustup`, which gets the right version by itself.

```sh
mkdir -p -m 700 ~/.config/edgegauge-update
ssh-keygen -t ed25519 -C '' -f ~/.config/edgegauge-update/key    # give it a passphrase
echo "edgegauge-update namespaces=\"edgegauge-update\" $(cat ~/.config/edgegauge-update/key.pub)" \
  > ~/.config/edgegauge-update/signers
```

Then write the devices in `~/.config/edgegauge-update/devices`, one per line: a name `ssh` knows, or
`here` for the master itself.

Whoever has the key and its passphrase can run any program as root on your devices: keep a copy
somewhere safe, and never on a device. Without it, make a new one and repeat the next step.

## Set up a device

One installed with `install.sh` is ready, if the key is edgegauge's. With a key of your own, or edgegauge
installed by hand, it needs `ssh-keygen`, `flock` and `curl`. Copy `packaging/edgegauge-update` and the master's `signers` to it
and, as root:

```sh
install -d -m 755 /var/lib/edgegauge-update
install -m 755 edgegauge-update /var/lib/edgegauge-update/edgegauge-update
install -m 644 signers /var/lib/edgegauge-update/signers
```

From then on the updater updates itself too, and the keys: a bundle brings the master's `signers`,
taken only if the key that signed it is one of them. That is how a spare key gets to the devices.
