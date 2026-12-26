# shellcheck shell=bash
# Sourced by scripts/test-service: what one device of the tailnet, a local program or a plugin
# could do to the service, at full size and under the unit's limits.

owner_address=100.64.0.30
cgroup=/sys/fs/cgroup/system.slice/edgegauge.service

# The devices are in a network namespace behind Tailscale's interface: connections from the machine
# itself all count as one client.
far='nsenter --net=/run/netns/devices'
devices_up() {
	x "ip netns add devices && ip link add tailscale0 type veth peer name tailnet1 netns devices &&
		ip addr add $tailnet4/32 dev tailscale0 && ip link set tailscale0 up &&
		$far ip link set tailnet1 up &&
		for a in 20 21 30; do $far ip addr add 100.64.0.\$a/32 dev tailnet1; done &&
		$far ip route add $tailnet4 dev tailnet1 && ip route add 100.64.0.0/24 dev tailscale0"
}

# attack <source> <attack.py arguments>: in the foreground, from an address of its own.
attack() {
	local source=$1
	shift
	echo "$far python3 -I /usr/share/edgegauge-test/attack.py $tailnet4 8470 --source $source $*"
}

# aside <log> <source> <arguments>: an attack that goes on while the checks are made.
aside() {
	local log=$1
	shift
	run podman exec -d "$box" sh -c "$(attack "$@") >$log"
	eventually 30 'the attacker holds what it opened' "grep -qx holding $log"
}

owner_gets_in() {
	check "the owner's page answers $1" "$(attack $owner_address probe)"
}

# Steps of 10 s between two moments that hold a figure, and all of them.
recorded() {
	x "$far curl -sf --interface $owner_address 'http://$tailnet4:8470/api/v1/history?series=cpu.usage_pct&period=10min'" |
		jq -r --argjson from "$1" --argjson to "$2" '[range(0; .points) as $i
			| {t: (.from_unix_s + $i * .step_s), v: .series[0].mean[$i]} | select(.t >= $from and .t < $to)]
			| "\(map(select(.v != null)) | length) \(length)"'
}

no_gap_since() {
	local found
	sleep 12
	found=$(recorded "$1" "$(($(date +%s) - 10))")
	# One step may be empty by itself: a sample a few ms off a step's edge lands in the next.
	if [ $((${found#* } - ${found% *})) -le 1 ]; then
		pass "sampled all along (${found% *} of ${found#* } steps)"
	else
		fail "gaps in the history: ${found% *} of ${found#* } steps"
	fi
}

taken_port() {
	run podman exec -d "$box" python3 -c 'import socket, time
s = socket.socket(); s.bind(("0.0.0.0", 8470)); s.listen(); time.sleep(30)'
	devices_up
	sleep 14
	equals 'a taken port is said once' "journalctl -u edgegauge | grep -c 'listen on $tailnet4:8470'" 1
	equals 'and does not end the agent' 'systemctl show -p NRestarts --value edgegauge' 0
	eventually 40 'it listens once the port is let go' "$(attack $owner_address probe)"
}

unfinished_requests() {
	local started
	started=$(date +%s)
	# The agent closes what is idle every 10 s: the count at the end must not fall on one of those moments.
	aside /run/half.log 100.64.0.20 --hold 35 half 1100
	for moment in 'at first' 'past the header time' 'and later'; do
		owner_gets_in "$moment"
		sleep 9
	done
	eventually 30 'the attack ends' 'grep -q held= /run/half.log'
	equals 'one device keeps 8 of its 1100 unfinished requests' 'tail -1 /run/half.log' 'held=8 of 1100'
	check 'the agent does not run out of descriptors' \
		'! journalctl -u edgegauge | grep -qE "Too many open files|accept_failed"'
	no_gap_since "$started"
}

# The largest request still answered, never read, on every connection two addresses can hold.
unread_answers() {
	local all=series=cpu.usage_pct id started
	for id in cpu.load_1m cpu.temperature_c memory.used_bytes memory.available_bytes memory.swap_used_bytes \
		network.rx_bytes_per_s network.tx_bytes_per_s; do
		all="$all&series=$id"
	done
	for id in 0 1 2 3 4 5 6 7; do all="$all&series=cpu.cores.frequency_mhz:$id"; done
	all="/api/v1/history?$all&from=0&to=4102444800"
	equals 'more than 1000 points are refused' \
		"$far $(http "--interface $owner_address 'http://$tailnet4:8470$all&points=10000'")" 400
	# Or the attack would only leave short refusals unread, and prove nothing.
	equals 'the largest request is answered' \
		"$far $(http "--interface $owner_address 'http://$tailnet4:8470$all&points=1000'")" 200
	started=$(date +%s)
	aside /run/unread1.log 100.64.0.20 --hold 55 unread 20 16 "'$all&points=1000'"
	aside /run/unread2.log 100.64.0.21 --hold 55 unread 20 16 "'$all&points=1000'"
	for moment in 'while answers wait' 'later' 'still later'; do
		sleep 14
		owner_gets_in "$moment"
	done
	check 'memory never reached MemoryHigh' "grep -qx 'high 0' $cgroup/memory.events"
	echo "        memory peak: $(x "cat $cgroup/memory.peak") bytes of $(x "cat $cgroup/memory.high")"
	no_gap_since "$started"
	owner_gets_in 'after the attack'
}

# A plugin that fills TasksMax while the history is asked for, the file thread idle long before.
forks_fill_the_tasks() {
	x 'touch /run/hog-tasks'
	for _ in 1 2 3; do
		sleep 12
		eventually 30 'a plugin fills the tasks' "[ \$(cat $cgroup/pids.current) -ge 120 ]"
		equals 'the history is answered with no room for a thread' \
			"$far $(http "--interface $owner_address 'http://$tailnet4:8470/api/v1/history?series=cpu.usage_pct&period=1h'")" 200
	done
	x 'rm /run/hog-tasks'
	equals 'and the agent never restarted' 'systemctl show -p NRestarts --value edgegauge' 0
}

load() {
	start "edgegauge-test-$1-load" "$1"
	taken_port
	sleep 20
	unfinished_requests
	unread_answers
	forks_fill_the_tasks
	remove "$box"
}
