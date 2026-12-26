#!/usr/bin/env bash
# Run by scripts/test-service-vm inside the virtual machine, as its root, from a copy of the
# repository's files. Usage: vm-guest.sh first_boot|after_reboot
set -uo pipefail
failures=0
tailnet4=100.64.0.7
tailnet6=fd7a:115c:a1e0::7
status_url=http://$tailnet4:8470/api/v1/status

pass() {
	echo "  ok    $1"
}

fail() {
	echo "  FAIL  $1"
	failures=$((failures + 1))
}

check() {
	if eval "$2" >/dev/null 2>&1; then pass "$1"; else fail "$1"; fi
}

eventually() {
	local end=$((SECONDS + $1))
	until eval "$3" >/dev/null 2>&1; do
		[ "$SECONDS" -lt "$end" ] || { fail "$2" && return 0; }
		sleep 1
	done
	pass "$2"
}

# The commands of one `sh` block under a heading of INSTALL.md, run as written.
install_block() {
	awk -v heading="$1" '$0 == heading { seen = 1; next }
		seen && /^```sh$/ { inside = 1; next }
		inside && /^```$/ { exit }
		inside { print }' docs/INSTALL.md >"/root/block.sh"
	[ -s /root/block.sh ] && bash -eu /root/block.sh
}

history_bytes() {
	cat /var/lib/private/edgegauge/*.egh 2>/dev/null | wc -c
}

answer() {
	curl -s -m 10 "$status_url"
}

# The interface is a cable to a machine of the tailnet, in a network namespace of its own.
tailnet_up() {
	ip netns add peer
	ip link add tailscale0 type veth peer name tailnet1 netns peer
	ip addr add $tailnet4/32 dev tailscale0
	ip addr add $tailnet6/128 dev tailscale0 nodad
	ip link set tailscale0 up
	ip -n peer addr add 100.64.0.20/32 dev tailnet1 && ip -n peer addr add fd7a:115c:a1e0::20/128 dev tailnet1 nodad
	ip -n peer link set lo up && ip -n peer link set tailnet1 up
	ip -n peer route add $tailnet4 dev tailnet1 src 100.64.0.20
	ip -n peer -6 route add $tailnet6 dev tailnet1 src fd7a:115c:a1e0::20
	ip route add 100.64.0.20 dev tailscale0 && ip -6 route add fd7a:115c:a1e0::20 dev tailscale0
}

# The same machine is a LAN neighbour too, on a second cable. One of its addresses there is of the
# tailnet's range, as a carrier may hand out.
peer_up() {
	ip link add veth0 type veth peer name veth1 netns peer
	ip addr add 10.99.0.1/24 dev veth0 && ip addr add fd99::1/64 dev veth0 nodad
	ip link set veth0 up
	for address in 10.99.0.2/24 100.64.0.21/32 192.168.50.2/32; do ip -n peer addr add $address dev veth1; done
	for address in fd99::2/64 fd00:50::2/128; do ip -n peer addr add $address dev veth1 nodad; done
	ip -n peer link set veth1 up
	ip -n peer route add $tailnet4 via 10.99.0.1 table 50 && ip -n peer -6 route add $tailnet6 via fd99::1 table 50
	for address in 100.64.0.21 192.168.50.2; do
		ip -n peer rule add from $address table 50 && ip route add $address via 10.99.0.2
	done
	ip -n peer -6 rule add from fd00:50::2 table 50 && ip -6 route add fd00:50::2 via fd99::2
	sysctl -qw net.ipv4.conf.all.rp_filter=0 net.ipv4.conf.veth0.rp_filter=0
	ip netns exec peer sysctl -qw net.ipv4.conf.all.rp_filter=0 net.ipv4.conf.veth1.rp_filter=0
}

# from_peer <source> <url>
from_peer() {
	ip netns exec peer curl -gsf -m 4 --interface "$1" -o /dev/null "$2"
}

wrong_clock_at_boot() {
	systemctl stop chronyd
	date -s '2020-01-01 00:00:00' >/dev/null
}

install_it() {
	check 'the install commands of INSTALL.md work' 'install_block "## Install"'
	install -m 644 config/phone.toml /etc/edgegauge/config.toml
	systemctl restart edgegauge
	check 'the service is active' 'systemctl is-active -q edgegauge'
	eventually 20 'it waits for the tailnet' 'journalctl -u edgegauge | grep -q waiting_for_tailnet'
}

clock() {
	tailnet_up
	eventually 12 'it listens once the address exists' 'curl -sf http://$tailnet4:8470/healthz'
	sleep 15
	check 'the wrong clock is reported as not synchronised' 'answer | grep -q "\"clock_synchronised\":false"'
	eventually 50 'timedated is let stop while the clock is not set' '! systemctl is-active -q systemd-timedated'
	systemctl stop edgegauge
	check 'and nothing of it is written' '[ "$(history_bytes)" = 0 ]'
	systemctl start edgegauge
	sleep 15
	date -s "@$1" >/dev/null
	mkdir -p /run/systemd/timesync && touch /run/systemd/timesync/synchronized
	sleep 25
	check 'after the jump it is synchronised' 'answer | grep -q "\"clock_synchronised\":true"'
	local oldest
	oldest=$(curl -s http://$tailnet4:8470/api/v1/capabilities | grep -o '"oldest_unix_s":[0-9]*' | cut -d: -f2)
	check 'and the history starts after the jump, not in 2020' "[ ${oldest:-0} -ge $1 ]"
}

selinux() {
	check 'SELinux is enforcing' '[ "$(getenforce)" = Enforcing ]'
	echo "        $(ps -eo label,user,comm | grep -w edgegauge | head -1)"
	# Without auditd there would be nothing to search, and the check would pass by itself.
	check 'the audit log is kept' 'systemctl is-active -q auditd'
	check 'no SELinux denial of the service' '! ausearch -m avc,user_avc -ts boot 2>/dev/null | grep -q edgegauge'
	check 'the kernel enforces the address filter' '! journalctl -b | grep -q "configures an IP firewall"'
}

# The firewall of the machine, set as INSTALL.md says.
firewalled() {
	peer_up
	systemctl start firewalld
	check 'the firewall commands of INSTALL.md work' 'install_block "### Firewall"'
	check 'a tailnet neighbour is let in by the firewall' 'from_peer 100.64.0.20 $status_url'
	check 'also over IPv6' 'from_peer fd7a:115c:a1e0::20 "http://[$tailnet6]:8470/healthz"'
	check 'a LAN neighbour is not' '! from_peer 192.168.50.2 $status_url'
}

# by_hand <listen address> <source> <url>: the same program with no unit around it.
by_hand() {
	edgegauge serve --address "$1" --config /root/outside.toml 2>/dev/null &
	sleep 2
	check "by hand, the neighbour at $2 gets through" "from_peer $2 '$3'"
	kill $! && wait $!
}

# Without the firewall the unit's IPAddressDeny= and the listener's interface stand. A copy run by hand shows that the
# path is open to whoever is not filtered.
filtered() {
	systemctl stop firewalld
	by_hand $tailnet4 192.168.50.2 "http://$tailnet4:8471/healthz"
	by_hand $tailnet4 100.64.0.21 "http://$tailnet4:8471/healthz"
	by_hand $tailnet6 fd00:50::2 "http://[$tailnet6]:8471/healthz"
	check 'the service filter lets the tailnet in' 'from_peer 100.64.0.20 $status_url'
	check 'and drops a LAN neighbour' '! from_peer 192.168.50.2 $status_url'
	check 'and one with an address of the tailnet range' '! from_peer 100.64.0.21 $status_url'
	check 'and one over IPv6' '! from_peer fd00:50::2 "http://[$tailnet6]:8470/healthz"'
	unfiltered
}

# The interface alone, as on a kernel that does not apply the filter.
unfiltered() {
	systemctl set-property --runtime edgegauge IPAddressAllow=any
	check 'with the filter off, the tailnet is let in' 'from_peer 100.64.0.20 $status_url'
	check 'and a LAN neighbour is still kept out' '! from_peer 192.168.50.2 $status_url'
	check 'also over IPv6' '! from_peer fd00:50::2 "http://[$tailnet6]:8470/healthz"'
	check 'this machine reaches its own address' 'curl -gsf -m 4 $status_url && curl -gsf -m 4 "http://[$tailnet6]:8470/healthz"'
	rm -r /run/systemd/system.control/edgegauge.service.d && systemctl daemon-reload
	# The filter in force is put in place anew only at a start.
	systemctl restart edgegauge
	eventually 12 'it is back with the filter' 'curl -gsf $status_url'
	check 'the filter is back' '! systemctl show -p IPAddressAllow --value edgegauge | grep -q "0.0.0.0/0"'
}

# What the unit keeps from the agent: tailscaled's socket, and a dump of its memory.
hidden() {
	local root=/proc/$(systemctl show -p MainPID --value edgegauge)/root
	check "tailscaled's socket is out of its sight" "[ -z \"\$(ls $root/run/tailscale)\" ]"
	local since
	since=$(date +%T)
	kill -ABRT "$(systemctl show -p MainPID --value edgegauge)"
	check 'a crash leaves no core' "sleep 8; journalctl --since $since | grep -q 'disable core dumping'"
	eventually 20 'and it is back' 'curl -sf http://$tailnet4:8470/healthz'
}

# A plugin that says who it can reach: this machine, a tailnet one and a LAN one.
reach_plugin() {
	cat >/usr/lib/edgegauge/plugins.d/reach <<'EOF'
#!/bin/sh
reach() { curl -s -m 1 -o /dev/null "http://$1:8482/" && echo 1 || echo 0; }
item() { printf '{"id":"%s","label":{"en":"%s","pt-BR":"%s"},"value":{"type":"number","number":%s,"unit":"count"},"state":"ok"}' "$1" "$1" "$1" "$(reach "$2")"; }
printf '{"schema":"edgegauge.plugin/v1","id":"reach","title":{"en":"Reach","pt-BR":"Alcance"},"items":[%s,%s,%s]}' \
	"$(item local 127.0.0.1)" "$(item tailnet 100.64.0.20)" "$(item lan 192.168.50.2)"
EOF
	chmod 755 /usr/lib/edgegauge/plugins.d/reach
}

# "id=number" for each item of the plugin above, from a status on stdin.
reach_items() {
	python3 -I -c '
import json, sys
plugins = json.load(sys.stdin)["plugins"]
items = [plugin["items"] for plugin in plugins if plugin["id"] == "reach"][0]
print(" ".join("%s=%d" % (item["id"], item["value"]["number"]) for item in items))'
}

outbound() {
	ip netns exec peer python3 -m http.server -b 0.0.0.0 8482 >/dev/null 2>&1 &
	local far=$!
	python3 -m http.server -b 127.0.0.1 8482 >/dev/null 2>&1 &
	local near=$!
	reach_plugin
	sleep 14
	local seen
	seen=$(answer | reach_items)
	[ "$seen" = 'local=1 tailnet=1 lan=0' ] && pass "a plugin reaches this machine and the tailnet only ($seen)" ||
		fail "a plugin's reach: $seen"
	rm /usr/lib/edgegauge/plugins.d/reach
	kill $far $near
}

# A shell that holds 600 MB in a variable: more than the service may have.
memory_limit() {
	printf '#!/bin/sh\nx=$(head -c 600M /dev/zero | tr "\\0" a)\n' >/usr/lib/edgegauge/plugins.d/hog
	chmod 755 /usr/lib/edgegauge/plugins.d/hog
	local cgroup=/sys/fs/cgroup/system.slice/edgegauge.service
	sleep 35
	check 'a plugin that eats memory fails alone' 'answer | grep -qE "\"id\":\"hog\",\"title\":null,\"failure\":\"(exit_status|timeout)\""'
	check 'and the agent goes on, never restarted' '[ "$(systemctl show -p NRestarts --value edgegauge)" = 0 ]'
	check 'the service never passed its limit' '[ "$(cat $cgroup/memory.peak)" -le "$(cat $cgroup/memory.max)" ]'
	check 'and it did reach the point where memory is held back' 'awk "/^high / { exit !(\$2 > 0) }" $cgroup/memory.events'
	echo "        peak $(cat $cgroup/memory.peak), $(tr '\n' ' ' <$cgroup/memory.events)"
	journalctl -u edgegauge | grep '"plugin_failed"' | grep hog | tail -1 | grep -o '{.*' | cut -c1-160
	rm /usr/lib/edgegauge/plugins.d/hog
}

figures() {
	install -m 755 -D /dev/stdin /usr/lib/edgegauge/plugins.d/phone <<'EOF'
#!/bin/sh
exec cat /usr/share/edgegauge-plugin-phone.json
EOF
	install -m 644 fixtures/plugin-phone.json /usr/share/edgegauge-plugin-phone.json
	edgegauge serve --config /root/outside.toml 2>/dev/null &
	local outside=$!
	sleep 24
	two_answers "$status_url" /root/inside.json
	two_answers http://127.0.0.1:8471/api/v1/status /root/outside.json
	kill $outside && wait $outside
	if python3 -I tests/service/compare_status.py /root/inside.json /root/outside.json; then
		pass 'every figure is the same inside and outside the sandbox'
	else
		fail 'the sandbox changes a figure'
	fi
}

# The first of two readings has no rates yet.
two_answers() {
	curl -s -m 10 "$1" >/dev/null
	sleep 2
	curl -s -m 10 "$1" >"$2"
}

outside_config() {
	sed '/^essential/a [server]\nport = 8471\n[history]\ndir = "/root/outside-history"' \
		config/phone.toml >/root/outside.toml
}

first_boot() {
	local now
	now=$(date +%s)
	outside_config
	# So that the shutdown can be read after the reboot.
	mkdir -p /var/log/journal && journalctl --flush
	wrong_clock_at_boot
	mkdir -p /run/tailscale && touch /run/tailscale/tailscaled.sock
	install_it
	clock "$now"
	figures
	firewalled
	filtered
	outbound
	memory_limit
	hidden
	selinux
	systemd-analyze security edgegauge | tail -1
	curl -s http://$tailnet4:8470/api/v1/capabilities | grep -o '"oldest_unix_s":[0-9]*' >/root/oldest
}

# The end of the previous boot's journal only: that boot crashes the service on purpose.
stopped_cleanly() {
	local end
	end=$(journalctl -b -1 -u edgegauge -o cat | tail -3)
	echo "$end" | grep -vE '^\{' | sed 's/^/        /'
	check 'it stopped cleanly at shutdown' \
		'grep -q "Deactivated successfully" <<<"$end" && ! grep -qE "history_flush_failed|Failed with result" <<<"$end"'
}

after_reboot() {
	check 'it started at boot, before the tailnet' 'systemctl is-active -q edgegauge && ! ss -ltnH "sport = :8470" | grep -q .'
	stopped_cleanly
	tailnet_up
	eventually 12 'it listens once the address is back' 'curl -sf http://$tailnet4:8470/healthz'
	check 'the history is older than the boot' \
		'[ "$(curl -s http://$tailnet4:8470/api/v1/capabilities | grep -o "\"oldest_unix_s\":[0-9]*")" = "$(cat /root/oldest)" ]'
	check 'metrics.d is there again' '[ "$(stat -c "%U:%G %a" /run/edgegauge/metrics.d)" = root:root\ 755 ]'
	cp edgegauge /root/newer
	check 'the update and go back commands work' 'install_block "## Update" && install_block "## Go back"'
	check 'and it answers after them' 'sleep 2; curl -sf http://$tailnet4:8470/healthz'
	check 'the remove commands work' 'install_block "## Remove"'
	check 'nothing of it is left but the history' \
		'! command -v edgegauge && ! id edgegauge && [ ! -e /etc/edgegauge ] && [ -d /var/lib/private/edgegauge ]'
}

"$1"
echo "  $failures failure(s) in $1"
[ "$failures" = 0 ]
