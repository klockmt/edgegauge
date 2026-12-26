#!/bin/sh
# Installs edgegauge, and is what `edgegauge setup|update|remove` run: the program holds this text,
# with packaging/hub.sh before it. Without a command it is `setup`:
#   curl -fsSL https://github.com/klockmt/edgegauge/releases/latest/download/install.sh | sudo sh
# DRY_RUN=1 shows what would be done. See docs/INSTALL.md.
set -eu
umask 022

repo=klockmt/edgegauge
signer=edgegauge-update # who signs, and what for: both are part of the signature
# The keys whose versions are accepted: the one in use, and a spare one kept away.
signers='edgegauge-update namespaces="edgegauge-update" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAwJkeZJR0HVB3hWHySF+2Mnx+pJ+vqLdd4bQ4JHqAcQ
edgegauge-update namespaces="edgegauge-update" ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIJavEVLUL0cAQXVAV0rqwGvMviuCmfkH8nk9ArW0Fnny'

root=${EDGEGAUGE_ROOT:-} # another root directory, for the tests
if [ "$(/usr/bin/id -u)" = 0 ]; then
	root=
	PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
	export PATH
fi
state=$root/var/lib/edgegauge-update
updater=$state/edgegauge-update
data=$root/var/lib/edgegauge
etc=$root/etc/edgegauge
config=$etc/config.toml
units=$root/etc/systemd/system
default_limit=1000000000
temporary=

say() { echo "edgegauge: $1"; }
die() {
	echo "edgegauge: $1" >&2
	exit 1
}

dry() { [ "${DRY_RUN:-}" = 1 ]; }
run() {
	if dry; then echo "+ $*"; else "$@"; fi
}

need_root() {
	[ -n "$root" ] || [ "$(/usr/bin/id -u)" = 0 ] || dry || die "$1 changes the system: run it with sudo"
}

need_installed() { [ -f "$config" ] || die 'edgegauge is not installed here: run its setup first'; }

make_temporary() {
	temporary=$(mktemp -d)
	trap 'rm -rf "$temporary"' EXIT
	trap 'exit 1' HUP INT TERM
}

# --- What the machine is ---

port() {
	found=$(sed -n 's/^[[:space:]]*port[[:space:]]*=[[:space:]]*\([0-9][0-9]*\).*/\1/p' "$config" 2>/dev/null | head -n 1)
	echo "${found:-8470}"
}

own_address() { tailscale ip -4 2>/dev/null | head -n 1; }
own_name() { tailscale status --peers=false 2>/dev/null | awk '$1 ~ /^100\./ { print $2; exit }'; }

# The path in full: sudo does not look in /usr/local/bin everywhere.
program() {
	for at in "$state/bin" "$root/usr/local/bin" "$root/usr/bin"; do
		[ ! -x "$at/edgegauge" ] || break
	done
	echo "$at/edgegauge"
}

check_machine() {
	[ -d "$root/run/systemd/system" ] || die 'this system does not run systemd, which edgegauge needs'
	case $(uname -m) in x86_64 | aarch64) ;; *) die "there is no edgegauge for $(uname -m), only for x86_64 and aarch64" ;; esac
	for tool in curl ssh-keygen flock tar cmp awk find systemd-sysusers systemd-tmpfiles; do
		command -v "$tool" >/dev/null || die "$tool is missing: install it (cmp comes in diffutils, ssh-keygen in the OpenSSH client) and run this again"
	done
	command -v tailscale >/dev/null || die 'Tailscale is missing: see https://tailscale.com/download'
	[ -n "$(own_address)" ] || die 'Tailscale is not connected: run "tailscale up" and then this again'
	[ -d "$root/sys/class/net/tailscale0" ] || die 'there is no tailscale0: edgegauge needs the network interface of Tailscale'
	dry || (: >"$units/.edgegauge") 2>/dev/null || die "$units cannot be written: this system takes its services from elsewhere"
	rm -f "$units/.edgegauge"
}

# --- Getting a version ---

fetch() {
	curl -q -fsSL --proto '=https' --connect-timeout 20 -o "$2" "$1" || die "could not get $1"
}

# release_at stable|beta: beta is the newest of all, a finished one included.
release_at() {
	at=https://github.com/$repo/releases
	[ "$1" = beta ] || {
		echo "$at/latest/download"
		return
	}
	fetch "https://api.github.com/repos/$repo/releases?per_page=1" "$temporary/newest"
	tag=$(sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' "$temporary/newest" | head -n 1)
	case $tag in v[0-9]*) ;; *) die 'there is no published version yet' ;; esac
	case $tag in *[!A-Za-z0-9.-]*) die "the newest version is called \"$tag\": expected something like v0.1.0" ;; esac
	echo "$at/download/$tag"
}

# Leaves bundle.tar and its signature in $temporary, and what is inside in $temporary/new.
get_version() {
	if [ -n "$2" ]; then
		cp "$2/bundle.tar" "$2/bundle.tar.sig" "$temporary/"
	else
		from=$(release_at "$1")
		say "getting it from $from"
		fetch "$from/bundle.tar" "$temporary/bundle.tar"
		fetch "$from/bundle.tar.sig" "$temporary/bundle.tar.sig"
	fi
	accepted=$state/signers
	[ -f "$accepted" ] || {
		accepted=$temporary/signers
		echo "$signers" >"$accepted"
	}
	ssh-keygen -Y verify -f "$accepted" -I "$signer" -n "$signer" -s "$temporary/bundle.tar.sig" \
		<"$temporary/bundle.tar" >/dev/null 2>&1 ||
		die "what was downloaded is not signed by edgegauge's key: nothing was changed"
	mkdir "$temporary/new"
	tar -xf "$temporary/bundle.tar" -C "$temporary/new"
}

channel() { cat "$state/channel" 2>/dev/null || echo stable; }
write_channel() { dry || echo "$1" >"$state/channel"; }

# --- Changing a file of the configuration ---

answers() {
	tries=0
	until curl -q --noproxy '*' -gsf -m 5 -o /dev/null "http://$(own_address):$(port)/healthz"; do
		tries=$((tries + 1))
		[ "$tries" -lt 45 ] || return 1
		sleep 1
	done
}

# start_again start|restart: systemd refuses the sixth start in 10 s, and would leave it off.
start_again() {
	systemctl reset-failed edgegauge 2>/dev/null || true
	systemctl "$1" edgegauge
}

restart_and_wait() { start_again restart && answers; }

# replace <file> [new content]: without content the file goes. The one from before comes back when
# edgegauge does not start with it.
replace() {
	if dry; then
		echo "+ change $1 and restart edgegauge"
		[ -z "${2:-}" ] || diff "$1" "$2" 2>/dev/null || true
		return
	fi
	rm -f "$1.before"
	[ ! -e "$1" ] || cp -p "$1" "$1.before"
	if [ -n "${2:-}" ]; then cp "$2" "$1.new" && chmod 644 "$1.new" && mv -f "$1.new" "$1"; else rm -f "$1"; fi
	if ! restart_and_wait; then
		if [ -e "$1.before" ]; then mv -f "$1.before" "$1"; else rm -f "$1"; fi
		restart_and_wait || true
		die "edgegauge did not start with the new $1: the one from before is back"
	fi
	rm -f "$1.before"
}

# bytes 500MB -> 500000000
bytes() {
	number=${1%[MG]B}
	case $number in '' | *[!0-9]* | 0* | ??????????*) number=0 ;; esac
	case $1 in *GB) number=$((number * 1000000000)) ;; *MB) number=$((number * 1000000)) ;; *) number=0 ;; esac
	[ "$number" -ge 1000000 ] && [ "$number" -le "$default_limit" ] || die "--cache $1: expected from 1MB to 1GB"
	echo "$number"
}

# The configuration with limit_bytes = $1 in [history].
with_limit() {
	awk -v line="limit_bytes = $1" '
		/^[ \t]*\[/ {
			if (inside && !done) { print line; done = 1 }
			inside = /^[ \t]*\[[ \t]*history[ \t]*\]/
		}
		inside && /^[ \t]*limit_bytes[ \t]*=/ { if (!done) print line; done = 1; next }
		{ print }
		END { if (!done) { if (!inside) print "\n[history]"; print line } }' "$config"
}

# --- The firewall ---

rules() {
	for family in 'ipv4 100.64.0.0/10' 'ipv6 fd7a:115c:a1e0::/48'; do
		echo "rule family=\"${family% *}\" source address=\"${family#* }\" port port=\"$(port)\" protocol=\"tcp\" accept"
	done
}

# firewalld add|remove: now and after the next start. No --reload, which drops the rules of Podman.
firewalld() {
	zone=$(firewall-cmd --get-zone-of-interface=tailscale0 2>/dev/null) || zone=$(firewall-cmd --get-default-zone)
	rules | while read -r rule; do
		for where in '' --permanent; do
			# shellcheck disable=SC2086 # no argument when empty
			run firewall-cmd -q $where --zone="$zone" "--$1-rich-rule=$rule" || exit 1
		done
	done
}

firewall() {
	if command -v firewall-cmd >/dev/null && firewall-cmd -q --state 2>/dev/null; then
		firewalld "$1" || die "firewalld did not take the change for port $(port)"
	elif command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q '^Status: active'; then
		delete=
		[ "$1" = add ] || delete=delete
		# shellcheck disable=SC2086
		run ufw $delete allow in on tailscale0 to any port "$(port)" proto tcp >/dev/null
	elif command -v nft >/dev/null && nft list chains 2>/dev/null | grep 'hook input' | grep -q 'policy drop'; then
		say "this machine has a firewall that edgegauge does not know: $1 this rule yourself"
		echo "  iifname \"tailscale0\" tcp dport $(port) accept"
		return
	else
		return 0
	fi
	if [ "$1" = add ]; then say "firewall: port $(port) is open to the tailnet only"; else say "firewall: port $(port) is closed"; fi
}

# --- setup, update, remove ---

essential_services() {
	for unit in ssh.service sshd.service; do
		systemctl cat "$unit" >/dev/null 2>&1 && printf '"%s", ' "$unit" && break
	done
	echo '"tailscaled.service"'
}

write_base() {
	run mkdir -p "$state" "$etc" "$root/etc/sysusers.d" "$root/etc/tmpfiles.d"
	dry && return
	[ -f "$state/signers" ] || echo "$signers" >"$state/signers"
	cp "$temporary/new/edgegauge-update" "$updater"
	chmod 755 "$updater"
	if [ ! -f "$root/usr/lib/sysusers.d/edgegauge.conf" ]; then
		cp "$temporary/new/sysusers.conf" "$root/etc/sysusers.d/edgegauge.conf"
		cp "$temporary/new/tmpfiles.conf" "$root/etc/tmpfiles.d/edgegauge.conf"
	fi
	[ -f "$config" ] ||
		sed "s/^essential = \[\]/essential = [$(essential_services)]/" "$temporary/new/config.toml" >"$config"
	systemd-sysusers edgegauge.conf
	systemd-tmpfiles --create edgegauge.conf
}

install_version() {
	get_version "$1" "$2"
	write_base
	if [ -n "$3" ] && ! dry; then
		with_limit "$3" >"$temporary/config"
		cp "$temporary/config" "$config"
	fi
	run "$updater" install "$temporary" || die 'nothing was installed: once that is solved, run this again'
	run systemctl enable -q edgegauge
	write_channel "$1"
}

change_limit() {
	with_limit "$1" >"$temporary/config"
	cmp -s "$temporary/config" "$config" || replace "$config" "$temporary/config"
}

closing_words() {
	say "ready: http://$(own_name):$(port), from any device of your tailnet"
	bin=$(program)
	cat <<-WORDS
		  what it watches:  $config
		  a newer version:  sudo $bin update
		  follow others:    sudo $bin hub, and then: sudo $bin device add
	WORDS
}

setup() {
	from='' limit='' wanted=$(channel)
	while [ $# -gt 0 ]; do
		case $1 in
		--beta) wanted=beta ;;
		--stable) wanted=stable ;;
		--cache)
			limit=$(bytes "${2:-}")
			shift
			;;
		--from)
			[ -f "${2:-}/bundle.tar" ] || die "--from \"${2:-}\": expected a directory with bundle.tar"
			from=$2
			shift
			;;
		*) die "setup $1: expected --cache <size>, --beta, --stable or --from <directory>" ;;
		esac
		shift
	done
	need_root setup
	check_machine
	make_temporary
	if [ -x "$updater" ] && [ -f "$state/release" ] && [ -z "$from" ]; then
		say 'already installed: the configuration stays as it is'
		write_channel "$wanted"
		[ -z "$limit" ] || change_limit "$limit"
	else
		install_version "$wanted" "$from" "$limit"
	fi
	firewall add
	closing_words
}

update() {
	wanted=$(channel)
	case ${1:-} in --beta) wanted=beta ;; --stable) wanted=stable ;; '') ;; *) die "update $1: expected --beta or --stable" ;; esac
	need_root update
	[ -x "$updater" ] || die 'this edgegauge was put here by hand: run setup once'
	make_temporary
	get_version "$wanted" ''
	published=$(sed -n 's/^published=//p' "$temporary/new/release")
	if [ "$published" -lt "$(cat "$state/newest" 2>/dev/null || echo 0)" ]; then
		say "what runs here is newer than the last $wanted version: the next one will come"
	else
		"$updater" install "$temporary"
	fi
	write_channel "$wanted"
}

remove() {
	case ${1:-} in '' | --all) ;; *) die "remove $1: expected nothing or --all" ;; esac
	need_root remove
	need_installed
	firewall remove
	run systemctl disable -q --now edgegauge || true
	run rm -rf "$units/edgegauge.service" "$units/edgegauge.service.d/50-edgegauge-update.conf" \
		"$root/etc/sysusers.d/edgegauge.conf" "$root/etc/tmpfiles.d/edgegauge.conf" \
		"$root/usr/local/bin/edgegauge" "$root/run/edgegauge" "$state"
	dry || rmdir "$units/edgegauge.service.d" 2>/dev/null || true
	run systemctl daemon-reload
	[ ! -e "$root/usr/bin/edgegauge" ] || say 'the one that came with the system is still there, turned off'
	if [ "${1:-}" != --all ]; then
		say "removed. The history ($data) and the configuration ($etc) are still there"
		return
	fi
	run rm -rf "$etc" "$root/var/lib/private/edgegauge" "$data"
	! id edgegauge >/dev/null 2>&1 || run userdel edgegauge || true
	say 'removed, with the history and the configuration'
}

# Last, and in one piece: a download that was cut does nothing.
main() {
	case ${1:-} in
	setup | update | remove) "$@" ;;
	hub | device)
		command -v "$1" >/dev/null || die "$1 is a command of the installed edgegauge"
		"$@"
		;;
	'' | --*) setup "$@" ;;
	*) die "$1: expected setup, update, remove, hub or device" ;;
	esac
}

main "$@"
