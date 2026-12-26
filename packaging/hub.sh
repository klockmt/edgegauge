# shellcheck shell=sh
# What `edgegauge hub` and `edgegauge device` run. Only functions: install.sh comes after it in the
# program, with what both use.

machines=${EDGEGAUGE_ROOT:-}/etc/edgegauge/hub.toml
[ "$(/usr/bin/id -u)" != 0 ] || machines=/etc/edgegauge/hub.toml
hub_limit=5000000000 # all the copies on a hub together

# --- The hub: which machines it follows is one line for each in hub.toml ---

need_hub() {
	need_installed
	! grep -q '^[[:space:]]*\[[[:space:]]*hub' "$config" ||
		die "$config lists machines under [hub.machines]: move the lines to $machines, under [machines]"
	[ -f "$machines" ] || [ "${1:-}" = any ] || die 'this machine is not the hub: run "edgegauge hub" first'
}

names() { sed -n 's/^[[:space:]]*\([A-Za-z0-9_-]*\)[[:space:]]*=.*/\1/p' "$1"; }
line_of() { grep -E "^[[:space:]]*$1[[:space:]]*=" "$2"; }
address_of() { line_of "$1" "$2" | grep -oE '[0-9]+(\.[0-9]+){3}'; }
# A line without a limit has the default one.
limits() {
	awk -v none="$default_limit" '/^[ \t]*[A-Za-z0-9_-]+[ \t]*=/ {
		limit = none
		if (match($0, /limit_bytes *= *[0-9]+/)) { limit = substr($0, RSTART, RLENGTH); sub(/.*= */, "", limit) }
		total += limit
	} END { printf "%.0f\n", total }'
}
line() { echo "$1 = { address = \"$2:8470\", limit_bytes = $3 }"; } # shortcut: port 8470, others by hand
empty_list() { printf '# The machines this hub follows, written by "edgegauge device".\n[machines]\n'; }

check_total() {
	[ "$(limits <"$1")" -le "$hub_limit" ] ||
		die "the copies would take more than 5 GB together: give a smaller one, as in --cache 500MB"
}

serves() { curl -q --noproxy '*' -gsf -m 4 "http://$1:8470/api/v1/$2" 2>/dev/null; }
is_edgegauge() { serves "$1" status | grep -q '"edgegauge.status/'; }
is_hub() { serves "$1" machines | grep -q '"id":"'; }

# "address name" of the Linux machines that are on, but this one.
peers() {
	tailscale status | awk -v own="$(own_address)" \
		'$1 ~ /^100\./ && $1 != own && $4 == "linux" && !/offline/ { print $1, $2 }'
}

other_hub() {
	peers | while read -r at name; do
		! is_hub "$at" || { echo "$at $name" && break; }
	done
}

become_hub() {
	need_hub any
	other=$(other_hub)
	if [ -f "$machines" ]; then
		say 'this machine is the hub already'
	else
		make_temporary
		empty_list >"$temporary/list"
		replace "$machines" "$temporary/list"
		say "this machine is the hub: http://$(own_name):$(port)"
	fi
	[ -z "$other" ] || say "${other#* } is a hub too: turn it off there with: sudo edgegauge hub --off"
	say "to follow a machine: sudo $(program) device add"
}

stop_being_hub() {
	need_hub any
	[ -f "$machines" ] || die 'this machine is not the hub'
	replace "$machines"
	say "this machine is not the hub any more; the copies it has stay in $data/machines"
}

# Stopped while it is copied, so that the last figures are on the disk.
export_hub() {
	need_hub
	[ -d "${1:-}" ] || die "hub --export \"${1:-}\": expected a directory"
	make_temporary
	cp "$machines" "$temporary/hub.toml"
	echo "$(own_address) $(own_name)" >"$temporary/hub"
	dry && say "would copy the list and $data/machines to $1/hub.tar" && return
	trap 'start_again start; rm -rf "$temporary"' EXIT
	systemctl stop edgegauge
	copies=
	[ ! -d "$data/machines" ] || copies=machines
	# shellcheck disable=SC2086 # no argument when empty
	tar -cf "$1/hub.tar" -C "$temporary" hub.toml hub -C "$data/" $copies
}

# The list of the hub from before, with that hub in the place of this machine.
taken_list() {
	own=$(own_address)
	limit=$default_limit
	if [ -f "$machines" ]; then cat "$machines"; else empty_list; fi >"$temporary/list"
	for name in $(names "$1/hub.toml"); do
		at=$(address_of "$name" "$1/hub.toml")
		its=$(line_of "$name" "$1/hub.toml" | limits)
		if [ "$at" = "$own" ]; then
			limit=$its
		elif ! line_of "$name" "$temporary/list" >/dev/null; then
			line "$name" "$at" "$its" >>"$temporary/list"
		fi
	done
	read -r at name <"$1/hub"
	case $name in '' | *[!A-Za-z0-9_-]*) die "the hub from before is called \"$name\": expected letters, digits, - and _" ;; esac
	line_of "$name" "$temporary/list" >/dev/null || line "$name" "$at" "$limit" >>"$temporary/list"
	check_total "$temporary/list"
}

# A copy that is here already stays: this machine goes on from its own.
take_copies() {
	mkdir -p "$data/machines"
	for copy in "$1"/machines/*/; do
		copy=${copy%/}
		[ ! -d "$copy" ] || [ -e "$data/machines/${copy##*/}" ] || mv "$copy" "$data/machines/"
	done
	chown -R "$(stat -c %u:%g "$data/")" "$data/machines"
}

import_hub() {
	need_hub any
	[ -f "${1:-}/hub.tar" ] || die "hub --import \"${1:-}\": expected a directory with hub.tar"
	make_temporary
	rm -rf "$state/taken"
	mkdir -p "$state"
	mkdir -m 700 "$state/taken"
	trap 'rm -rf "$temporary" "$state/taken"' EXIT
	tar -xf "$1/hub.tar" -C "$state/taken"
	[ -z "$(find "$state/taken" ! -type f ! -type d)" ] || die 'hub.tar holds something that is not a file'
	taken_list "$state/taken"
	dry && cat "$temporary/list" && return
	trap 'start_again start; rm -rf "$temporary" "$state/taken"' EXIT
	systemctl stop edgegauge
	take_copies "$state/taken"
	replace "$machines" "$temporary/list"
	say "this machine is the hub: http://$(own_name):$(port)"
}

# --- The hub, chosen from another machine ---

# on <name> <command>: there by ssh, or here. A terminal, for the password of sudo.
on() {
	where=$1
	shift
	if dry; then
		echo "+ on $where: $*"
	elif [ "$where" = "$(own_name)" ]; then
		sh -c "$*"
	else
		ssh -t "$where" "$*"
	fi
}

quietly_on() {
	where=$1
	shift
	# shellcheck disable=SC2029 # meant to be put in here
	if [ "$where" = "$(own_name)" ]; then sh -c "$*"; else ssh "$where" "$*"; fi
}

remote_edgegauge() {
	echo "sudo sh -c 'for at in $state/bin $root/usr/local/bin $root/usr/bin; do [ ! -x \$at/edgegauge ] || exec \$at/edgegauge $*; done; exit 1'"
}

# A directory there to hand the copies over in; the name goes into commands, and that machine chose it.
hand_over_at() {
	dir=$(quietly_on "$1" 'mktemp -d /var/tmp/edgegauge-hub.XXXXXX' </dev/null) || die "$1 does not answer by ssh"
	case ${dir#/var/tmp/edgegauge-hub.} in '' | *[!A-Za-z0-9]*) die "$1 gave a wrong directory" ;; esac
	echo "$dir"
}

move_hub() {
	old=$1 new=$2
	dry && say "would move the hub from $old to $new, with the copies" && return
	there=$(hand_over_at "$old")
	here=$(hand_over_at "$new") || {
		quietly_on "$old" "rm -r $there" </dev/null || true
		exit 1
	}
	status=0
	{ on "$old" "$(remote_edgegauge hub --export "$there")" &&
		quietly_on "$old" "cat $there/hub.tar" </dev/null | quietly_on "$new" "cat > $here/hub.tar" &&
		on "$new" "$(remote_edgegauge hub --import "$here")"; } || status=1
	quietly_on "$old" "rm -r $there" </dev/null || true
	quietly_on "$new" "rm -r $here" </dev/null || true
	[ "$status" = 0 ] || die "$new did not take over: $old is still the hub"
	on "$old" "$(remote_edgegauge hub --off)" || die "$new is the hub, but $old did not stop being one: run \"edgegauge hub --off\" there"
}

choose_hub() {
	[ -n "$root" ] || [ "$(/usr/bin/id -u)" != 0 ] || die "hub $1: run it without sudo, it goes there with your ssh"
	at=$(tailscale ip -4 "$1" 2>/dev/null | head -n 1)
	[ -n "$at" ] || die "$1 is not a machine of your tailnet"
	is_edgegauge "$at" || die "no edgegauge answers on $1: install it there first"
	old=$(own_address)
	if is_hub "$old"; then old="$old $(own_name)"; else old=$(other_hub); fi
	if [ -z "$old" ]; then
		on "$1" "$(remote_edgegauge hub)"
	elif [ "${old% *}" = "$at" ]; then
		say "$1 is the hub already"
	else
		move_hub "${old#* }" "$1"
	fi
}

hub() {
	case ${1:-} in
	'' | --*) need_root hub ;;
	*[!A-Za-z0-9-]* | -*) die "hub $1: expected the name of a machine" ;;
	esac
	case ${1:-} in
	'') become_hub ;;
	--off) stop_being_hub ;;
	--export) export_hub "${2:-}" ;;
	--import) import_hub "${2:-}" ;;
	--*) die "hub $1: expected --off or the name of a machine" ;;
	*) choose_hub "$1" ;;
	esac
}

# --- device ---

# The machines with edgegauge that are not followed yet; the answer comes from the terminal.
choose_device() {
	say 'looking for edgegauge on your tailnet' >&2
	peers | while read -r at name; do
		grep -qF "\"$at" "$machines" || ! is_edgegauge "$at" || echo "$name"
	done >"$temporary/found"
	[ -s "$temporary/found" ] || die 'no other machine has an edgegauge that answers'
	awk '{ print "  " NR ") " $0 }' "$temporary/found" >&2
	printf 'edgegauge: which one? [1] ' >&2
	read -r answer || true
	answer=${answer:-1}
	case $answer in *[!0-9]*) answer=0 ;; esac
	name=$(awk -v n="$answer" 'NR == n' "$temporary/found")
	[ -n "$name" ] || die 'that is not in the list: nothing was changed'
	echo "$name"
}

without() { grep -vE "^[[:space:]]*$1[[:space:]]*=" "$machines"; }
check_name() {
	case $1 in '' | -* | *[!A-Za-z0-9_-]*) die "device \"$1\": expected letters, digits, - and _" ;; esac
}

add_device() {
	name='' limit=
	while [ $# -gt 0 ]; do
		case $1 in
		--cache)
			limit=$(bytes "${2:-}")
			shift
			;;
		*) check_name "$1" && name=$1 ;;
		esac
		shift
	done
	make_temporary
	[ -n "$name" ] || name=$(choose_device)
	# One that is followed keeps its address, whatever it is called on the tailnet.
	at=$(address_of "$name" "$machines") || at=$(tailscale ip -4 "$name" 2>/dev/null | head -n 1)
	[ -n "$at" ] || die "$name is not a machine of your tailnet"
	[ "$at" != "$(own_address)" ] || die "$name is this machine, which is always in the list"
	! without "$name" | grep -qF "\"$at" || die "$name is followed already, under another name: see edgegauge device list"
	is_edgegauge "$at" || die "no edgegauge answers on $name: install it there first"
	{ without "$name" && line "$name" "$at" "${limit:-$default_limit}"; } >"$temporary/list"
	check_total "$temporary/list"
	replace "$machines" "$temporary/list"
	dry || say "$name is followed: http://$(own_name):$(port)"
}

remove_device() {
	check_name "${1:-}"
	line_of "$1" "$machines" >/dev/null || die "$1 is not in the list: see edgegauge device list"
	make_temporary
	without "$1" >"$temporary/list"
	replace "$machines" "$temporary/list"
	dry || say "$1 is not followed any more; its copy stays in $data/machines/$1"
}

list_devices() {
	now=$(serves "$(own_address)" machines || true)
	for name in $(names "$machines"); do
		state_now=$(echo "$now" | tr '{' '\n' | sed -n "s/^\"id\":\"$name\",.*\"state\":\"\([a-z]*\)\",\"age_s\":\([0-9]*\).*/\1, \2 s ago/p")
		echo "$name  $(address_of "$name" "$machines")  $(($(line_of "$name" "$machines" | limits) / 1000000)) MB  ${state_now:-nothing yet}"
	done
}

device() {
	action=${1:-}
	[ $# = 0 ] || shift
	case $action in add | remove) need_root "device $action" ;; list) ;; *) die "device $action: expected add, list or remove" ;; esac
	need_hub
	case $action in add) add_device "$@" ;; remove) remove_device "$@" ;; list) list_devices ;; esac
}
