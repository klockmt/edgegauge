// Made-up figures shared by every mockup, so that only the look differs between them.
// Pick the situation in the address: ?state=ok (default), ?state=problem or ?state=offline.
// Every figure can be null: "could not be read". A page shows that as "sem dados", never as 0.
(function () {
	'use strict';

	const PERIODS = {
		'15min': { label: '15 min', points: 90, stepS: 10 },
		'1h': { label: '1 h', points: 60, stepS: 60 },
		'24h': { label: '24 h', points: 96, stepS: 900 },
		'7d': { label: '7 dias', points: 168, stepS: 3600 },
	};

	// Same seed, same curve: the mockups draw identical charts.
	function random(seed) {
		return function () {
			seed = (seed * 1664525 + 1013904223) >>> 0;
			return seed / 4294967296;
		};
	}

	// A curve that ends exactly at `last`, the figure shown next to it.
	function curve(seed, last, swing, min, max) {
		const out = {};
		Object.keys(PERIODS).forEach(function (key, i) {
			const next = random(seed * 97 + i);
			const n = PERIODS[key].points;
			const values = [];
			let v = last;
			for (let k = 0; k < n; k++) {
				values.unshift(Math.round(v * 10) / 10);
				v += (next() - 0.5) * swing + (last - v) * 0.12;
				if (next() > 0.96) v += swing * 1.6;
				v = Math.min(max, Math.max(min, v));
			}
			out[key] = values;
		});
		return out;
	}

	function phone() {
		return {
			id: 'moto-g60', name: 'moto-g60', kind: 'phone', kindLabel: 'Celular', online: true, lastSeenS: 1,
			system: { os: 'Duranium', kernel: '7.3.0', arch: 'aarch64', agent: '0.1.0', uptimeS: 1096860 },
			cpu: {
				usagePct: 18, tempC: 47, load: [0.84, 0.71, 0.66],
				cores: [31, 24, 12, 9, 22, 14, 18, 15],
				freqMhz: [1209, 1209, 998, 998, 1209, 998, 2208, 2208],
				history: curve(3, 18, 14, 2, 100),
			},
			memory: { totalMb: 3546, usedMb: 1034, availableMb: 2512, swapTotalMb: 1773, swapUsedMb: 96, history: curve(5, 29, 3, 10, 100) },
			disks: [{ mount: '/', totalGb: 95, usedGb: 7.4, readMbS: 0.4, writeMbS: 1.2 }],
			network: { iface: 'eth0', label: 'Ethernet', rxMbitS: 6.2, txMbitS: 1.8, rxHistory: curve(7, 6.2, 9, 0, 95), txHistory: curve(11, 1.8, 4, 0, 40) },
			temps: [{ name: 'Processador', c: 47 }, { name: 'Bateria', c: 33 }, { name: 'Carregador', c: 38 }, { name: 'Memória flash', c: 36 }],
			processes: [
				{ name: 'AdGuardHome', pid: 912, user: 'adguard', cpuPct: 4.1, memMb: 148 },
				{ name: 'tailscaled', pid: 701, user: 'root', cpuPct: 2.6, memMb: 61 },
				{ name: 'edgegauge', pid: 1204, user: 'edgegauge', cpuPct: 0.7, memMb: 9 },
				{ name: 'NetworkManager', pid: 588, user: 'root', cpuPct: 0.4, memMb: 18 },
				{ name: 'systemd-journald', pid: 301, user: 'root', cpuPct: 0.3, memMb: 24 },
				{ name: 'hanoip-bot', pid: 990, user: 'bot', cpuPct: 0.1, memMb: 5 },
			],
			failedServices: [],
			containers: null, // this machine runs none: hide the block
			plugin: {
				title: 'Celular',
				battery: { pct: 78, limitPct: 80, charging: true, watts: 2.9, volts: 4.12, tempC: 33, cycles: 212, energyTodayWh: 41.6, aboveLimitTodayS: 0 },
				boot: { slot: 'b', markedGood: true },
				watchdog: { active: true, resets: 0 },
			},
			problems: [],
		};
	}

	function cloud() {
		return {
			id: 'oracle-vm', name: 'oracle-vm', kind: 'server', kindLabel: 'Servidor', online: true, lastSeenS: 2,
			system: { os: 'Oracle Linux 10.3', kernel: '6.12.0', arch: 'aarch64', agent: '0.1.0', uptimeS: 3704400 },
			cpu: {
				usagePct: 11, tempC: null, load: [0.42, 0.38, 0.35],
				cores: [14, 9, 12, 8], freqMhz: [null, null, null, null],
				history: curve(13, 11, 10, 1, 100),
			},
			memory: { totalMb: 22945, usedMb: 7228, availableMb: 15717, swapTotalMb: 4095, swapUsedMb: 0, history: curve(17, 32, 2, 10, 100) },
			disks: [{ mount: '/', totalGb: 178, usedGb: 14, readMbS: 0.1, writeMbS: 0.6 }],
			network: { iface: 'enp0s6', label: 'Ethernet', rxMbitS: 2.4, txMbitS: 3.1, rxHistory: curve(19, 2.4, 5, 0, 200), txHistory: curve(23, 3.1, 6, 0, 200) },
			temps: [],
			processes: [
				{ name: 'postgres', pid: 2210, user: 'app', cpuPct: 3.2, memMb: 412 },
				{ name: 'web-app', pid: 2304, user: 'app', cpuPct: 2.8, memMb: 286 },
				{ name: 'edgegauge', pid: 1377, user: 'edgegauge', cpuPct: 0.5, memMb: 11 },
				{ name: 'tailscaled', pid: 1102, user: 'root', cpuPct: 0.4, memMb: 58 },
				{ name: 'conmon', pid: 2198, user: 'app', cpuPct: 0.1, memMb: 3 },
			],
			failedServices: [],
			containers: [
				{ name: 'web-app', state: 'running', uptimeS: 950400, cpuPct: 2.8, memMb: 286 },
				{ name: 'postgres', state: 'running', uptimeS: 950400, cpuPct: 3.2, memMb: 412 },
				{ name: 'nightly-job', state: 'stopped', uptimeS: null, cpuPct: null, memMb: null },
			],
			plugin: null,
			problems: [],
		};
	}

	// level: 'warn' (atenção) or 'crit' (problema)
	function withProblems(machines) {
		const p = machines[0], c = machines[1];
		p.cpu.usagePct = 91; p.cpu.tempC = 71; p.cpu.load = [9.12, 7.4, 4.8];
		p.cpu.cores = [98, 95, 88, 92, 97, 84, 89, 85]; p.cpu.history = curve(29, 91, 16, 8, 100);
		p.temps[0].c = 71;
		p.disks[0].usedGb = 91.2;
		p.failedServices = ['adguardhome.service'];
		p.processes = p.processes.filter(function (x) { return x.name !== 'AdGuardHome'; });
		p.processes.unshift({ name: 'btrfs-cleaner', pid: 4410, user: 'root', cpuPct: 74.3, memMb: 2 });
		p.problems = [
			{ level: 'crit', item: 'Disco /', text: '96% usado, restam 3,8 GB', sinceS: 1260 },
			{ level: 'crit', item: 'adguardhome.service', text: 'O serviço falhou', sinceS: 340 },
		];
		c.memory.usedMb = 19960; c.memory.availableMb = 2985; c.memory.history = curve(31, 87, 4, 10, 100);
		c.problems = [{ level: 'warn', item: 'Memória', text: '13% disponível, 2,9 GB', sinceS: 780 }];
		return machines;
	}

	// The phone stopped answering: its figures are the last known ones, and must look old.
	function withOffline(machines) {
		machines[0].online = false;
		machines[0].lastSeenS = 540;
		machines[0].problems = [{ level: 'crit', item: 'Sem resposta', text: 'Último contato há 9 min', sinceS: 540 }];
		return machines;
	}

	const asked = new URLSearchParams(typeof location === 'undefined' ? '' : location.search).get('state');
	const build = { ok: function (m) { return m; }, problem: withProblems, offline: withOffline };
	const state = Object.prototype.hasOwnProperty.call(build, asked) ? asked : 'ok';

	globalThis.EDGEGAUGE = { state: state, periods: PERIODS, machines: build[state]([phone(), cloud()]) };
})();
