// List of machines that opens one detail screen each. The address hash holds the open machine, so the
// browser's back closes it. From 900 px on both are side by side and the hash only picks the machine.
(function () {
	'use strict';

	const { machines, periods } = globalThis.EDGEGAUGE;
	const NO_DATA = 'sem dados';
	const LEVEL_WORD = { warn: 'Atenção', crit: 'Problema' };
	const ICONS = {
		back: 'M12.5 4.5 7 10l5.5 5.5',
		open: 'M8 5l5 5-5 5',
		ok: 'M4.5 10.5l3.7 3.7 7.3-8',
		warn: 'M10 3.2 17.4 16.3H2.6zM10 8v3.8M10 13.9v.2',
		crit: 'M6.9 2.8h6.2l4.1 4.1v6.2l-4.1 4.1H6.9l-4.1-4.1V6.9zM10 6.4v4.4M10 13.3v.2',
	};
	const wide = matchMedia('(min-width: 900px) and (min-height: 500px)');
	const listBox = document.getElementById('list');
	const detailBox = document.getElementById('detail');
	const periodBox = document.getElementById('period');
	let period = '1h';
	let charts = []; // each one: { box, draw }, redrawn when the period changes

	// ---- building nodes; figures and names go in as text, never as markup ----

	function add(node, children) {
		children.flat().forEach(function (c) { if (c !== null) node.append(c); });
		return node;
	}

	function el(tag, attrs, ...children) {
		const node = document.createElement(tag);
		Object.entries(attrs || {}).forEach(function ([k, v]) { if (v !== null) node.setAttribute(k, v); });
		return add(node, children);
	}

	function svg(tag, attrs, ...children) {
		const node = document.createElementNS('http://www.w3.org/2000/svg', tag);
		Object.entries(attrs).forEach(function ([k, v]) { node.setAttribute(k, v); });
		return add(node, children);
	}

	function icon(name) {
		return svg('svg', { class: 'icon icon-' + name, viewBox: '0 0 20 20', 'aria-hidden': 'true' }, svg('path', { d: ICONS[name] }));
	}

	// ---- figures as text ----

	function num(value, unit, digits) {
		if (value === null || value === undefined) return NO_DATA;
		return value.toLocaleString('pt-BR', { maximumFractionDigits: digits === undefined ? 1 : digits }) + (unit || '');
	}

	function pct(value) { return num(value, '%', 0); }

	function ratio(used, total) {
		return used === null || !total ? null : used / total * 100;
	}

	function size(mb) {
		if (mb === null) return NO_DATA;
		return mb < 1024 ? num(mb, ' MB', 0) : num(mb / 1024, ' GB');
	}

	function span(s) {
		if (s === null) return NO_DATA;
		if (s < 60) return s + ' s';
		if (s < 3600) return Math.floor(s / 60) + ' min';
		if (s < 172800) return Math.floor(s / 3600) + ' h';
		return Math.floor(s / 86400) + ' dias';
	}

	function plural(n, one, many) { return n + ' ' + (n === 1 ? one : many); }

	// ---- what is wrong ----

	function worst(machine) {
		if (machine.problems.some(function (p) { return p.level === 'crit'; })) return 'crit';
		return machine.problems.length ? 'warn' : 'ok';
	}

	function stateLine(machine) {
		if (!machine.online) return 'Sem resposta há ' + span(machine.lastSeenS);
		const level = worst(machine);
		if (level === 'ok') return 'Tudo bem';
		if (level === 'warn') return 'Pede atenção';
		const warnings = machine.problems.filter(function (p) { return p.level === 'warn'; }).length;
		return plural(machine.problems.length - warnings, 'problema', 'problemas') +
			(warnings ? ' e ' + plural(warnings, 'item em atenção', 'itens em atenção') : '');
	}

	// The problem that is about one figure, so that the figure itself can carry the sign.
	function problemOf(machine, item) {
		return machine.problems.find(function (p) { return p.item.startsWith(item); }) || null;
	}

	function answer() {
		const bad = machines.filter(function (m) { return worst(m) !== 'ok'; });
		if (!bad.length) return ['Tudo certo', 'Os ' + machines.length + ' servidores respondem e nada pede atenção.'];
		bad.sort(function (a, b) { return (worst(a) === 'crit' ? 0 : 1) - (worst(b) === 'crit' ? 0 : 1); });
		const rest = machines.filter(function (m) { return m !== bad[0]; }).map(function (m) {
			return m.name + (worst(m) === 'ok' ? ' está bem.' : headline(m) + '.');
		});
		return [bad[0].name + headline(bad[0]), rest.join(' ')];
	}

	function headline(machine) {
		if (!machine.online) return ' não responde';
		if (worst(machine) === 'warn') return ' pede atenção';
		return ' tem ' + stateLine(machine);
	}

	function problemList(machine) {
		// "No answer" is already the state line of an offline machine: saying it twice helps nobody.
		const items = machine.problems.filter(function (p) { return machine.online || p.item !== 'Sem resposta'; });
		if (!items.length) return null;
		items.sort(function (a, b) { return (a.level === 'warn') - (b.level === 'warn'); });
		return el('ul', { class: 'problems' }, items.map(function (p) {
			const since = machine.online ? el('span', { class: 'since' }, 'há ' + span(p.sinceS)) : null;
			return el('li', { class: p.level }, icon(p.level),
				el('span', { class: 'what' }, p.item), since,
				el('span', { class: 'why' }, el('b', {}, LEVEL_WORD[p.level] + ': '), p.text));
		}));
	}

	// ---- charts ----

	// `lines`: [{ values, name, unit }]. One shared scale from 0 to `max`.
	function linePath(values, max) {
		return values.map(function (v, i) {
			const x = (i / (values.length - 1) * 1000).toFixed(1);
			return (i ? 'L' : 'M') + x + ' ' + (99 - Math.min(v / max, 1) * 98).toFixed(2);
		}).join('');
	}

	function range(line) {
		return num(Math.min(...line.values)) + ' a ' + num(Math.max(...line.values), line.unit);
	}

	function drawing(lines, max, label) {
		return svg('svg', { class: 'plot', viewBox: '0 0 1000 100', preserveAspectRatio: 'none', role: 'img', 'aria-label': label },
			lines.map(function (line, i) { return svg('path', { class: 'line line-' + i, d: linePath(line.values, max) }); }));
	}

	function describe(title, lines) {
		return title + ', ' + periods[period].label + ': ' + lines.map(function (l) {
			return (l.name ? l.name + ' ' : '') + 'de ' + range(l);
		}).join('; ');
	}

	function roundMax(value) {
		return [1, 2, 5, 10, 20, 50, 100, 200, 500, 1000].find(function (step) { return value <= step; }) || value;
	}

	// The axis of a machine that stopped answering ends at its last reading, not now.
	function axis(machine) {
		const p = periods[period];
		const age = machine.online ? 0 : machine.lastSeenS;
		return el('div', { class: 'axis', 'aria-hidden': 'true' },
			el('span', {}, 'há ' + span(p.points * p.stepS + age)),
			el('span', {}, age ? 'última leitura, há ' + span(age) : 'agora'));
	}

	function chart(machine, title, unit, fixedMax, read) {
		const box = el('div', { class: 'band' });
		charts.push({ box: box, draw: function () {
			const lines = read(period);
			const top = fixedMax || roundMax(Math.max(...lines.flatMap(function (l) { return l.values; })));
			const peak = Math.max(...lines.flatMap(function (l) { return l.values; }));
			box.replaceChildren(
				el('div', { class: 'axis', 'aria-hidden': 'true' }, el('span', {}, num(top, unit)),
					el('span', {}, lines.length === 1 ? 'variou de ' + range(lines[0]) : 'pico de ' + num(peak, unit))),
				drawing(lines, top, describe(title, lines)), axis(machine));
		} });
		return box;
	}

	function spark(machine) {
		const box = el('div', { class: 'spark' });
		charts.push({ box: box, draw: function () {
			const line = { values: machine.cpu.history[period], unit: '%' };
			box.replaceChildren(drawing([line], 100, describe('CPU', [line])),
				el('p', { 'aria-hidden': 'true' }, 'CPU em ' + periods[period].label));
		} });
		return box;
	}

	function drawCharts() {
		charts = charts.filter(function (c) { return c.box.isConnected; });
		charts.forEach(function (c) { c.draw(); });
	}

	function meter(value, level) {
		const fill = el('span', {});
		fill.style.width = (value === null ? 0 : Math.min(value, 100)) + '%';
		return el('span', { class: 'meter ' + (level || ''), 'aria-hidden': 'true' }, fill);
	}

	// ---- the list ----

	function smallFigure(name, value, problem) {
		return el('span', { class: 'figure ' + (problem ? problem.level : '') },
			el('span', { class: 'label' }, name),
			el('span', { class: 'value' }, problem ? icon(problem.level) : null, pct(value)));
	}

	function rowFigures(machine) {
		const disk = machine.disks[0];
		return el('span', { class: 'figures' },
			smallFigure('CPU', machine.cpu.usagePct, null),
			smallFigure('Memória', ratio(machine.memory.usedMb, machine.memory.totalMb), problemOf(machine, 'Memória')),
			smallFigure('Disco', disk ? ratio(disk.usedGb, disk.totalGb) : null, problemOf(machine, 'Disco')));
	}

	function row(machine) {
		const level = worst(machine);
		const link = el('a', { class: 'open', href: '#' + machine.id },
			el('h2', { class: 'name' }, machine.name),
			el('span', { class: 'state ' + level }, icon(level), stateLine(machine)), icon('open'));
		link.addEventListener('click', function (event) {
			if (event.ctrlKey || event.metaKey || event.shiftKey) return;
			event.preventDefault();
			openMachine(machine.id);
		});
		const old = machine.online ? null : el('p', { class: 'old' }, 'Valores de ' + span(machine.lastSeenS) + ' atrás');
		return el('li', { class: 'machine' + (machine.online ? '' : ' stale'), 'data-id': machine.id },
			link, problemList(machine), rowFigures(machine), old, spark(machine));
	}

	function renderList() {
		const [title, text] = answer();
		listBox.replaceChildren(
			el('h1', { id: 'answer', tabindex: '-1' }, title), el('p', { class: 'lead' }, text),
			el('ul', { class: 'machines' }, machines.map(row)));
	}

	// ---- the detail screen ----

	function metric(title, figure, problem, sentence, ...rest) {
		return el('section', { class: 'metric' },
			el('div', { class: 'head ' + (problem ? problem.level : '') }, el('h3', {}, title),
				figure === null ? null : el('span', { class: 'value' }, problem ? icon(problem.level) : null, figure)),
			sentence ? el('p', {}, sentence) : null, rest);
	}

	function cpu(m) {
		const load = m.cpu.load ? m.cpu.load.map(function (v) { return num(v, '', 2); }) : null;
		const heat = m.cpu.tempC === null ? 'Temperatura: ' + NO_DATA : num(m.cpu.tempC, ' °C');
		const text = heat + '. Carga ' + (load ? load[0] + ' em 1 min, ' + load[1] + ' em 5 e ' + load[2] + ' em 15.' : NO_DATA + '.');
		return metric('CPU', pct(m.cpu.usagePct), null, text, chart(m, 'CPU', '%', 100, function (p) {
			return [{ values: m.cpu.history[p], unit: '%' }];
		}));
	}

	function memory(m) {
		const x = m.memory;
		const used = x.usedMb === null ? 'Em uso: ' + NO_DATA : size(x.usedMb) + ' de ' + size(x.totalMb) + ' em uso';
		const free = x.availableMb === null ? 'disponível: ' + NO_DATA : size(x.availableMb) + ' disponíveis';
		const text = used + ', ' + free + '. Swap: ' + size(x.swapUsedMb) + '.';
		return metric('Memória', pct(ratio(x.usedMb, x.totalMb)), problemOf(m, 'Memória'), text, chart(m, 'Memória', '%', 100, function (p) {
			return [{ values: x.history[p], unit: '%' }];
		}));
	}

	function network(m) {
		const n = m.network;
		const legend = el('dl', { class: 'legend' },
			el('div', {}, el('dt', { class: 'key-0' }, 'Recebendo'), el('dd', {}, num(n.rxMbitS, ' Mbit/s'))),
			el('div', {}, el('dt', { class: 'key-1' }, 'Enviando'), el('dd', {}, num(n.txMbitS, ' Mbit/s'))));
		return metric('Rede', null, null, n.label + ', ' + n.iface, legend, chart(m, 'Rede', ' Mbit/s', null, function (p) {
			return [{ values: n.rxHistory[p], unit: ' Mbit/s', name: 'recebendo' }, { values: n.txHistory[p], unit: ' Mbit/s', name: 'enviando' }];
		}));
	}

	function disks(m) {
		return m.disks.map(function (d) {
			const used = ratio(d.usedGb, d.totalGb);
			const problem = problemOf(m, 'Disco ' + d.mount);
			const free = d.usedGb === null ? null : d.totalGb - d.usedGb;
			return metric('Disco ' + d.mount, pct(used), problem,
				free === null ? 'Em uso: ' + NO_DATA + '.' : num(d.usedGb, ' GB') + ' de ' + num(d.totalGb, ' GB') + ' em uso, restam ' + num(free, ' GB') + '.',
				meter(used, problem && problem.level),
				el('p', {}, 'Lendo ' + num(d.readMbS, ' MB/s') + ', gravando ' + num(d.writeMbS, ' MB/s') + '.'));
		});
	}

	function pairs(items) {
		return el('dl', { class: 'pairs' }, items.map(function ([name, value]) {
			return el('div', {}, el('dt', {}, name), el('dd', {}, value));
		}));
	}

	function temperature(m) {
		if (!m.temps.length) return metric('Temperatura', NO_DATA, null, 'Este servidor não informa temperaturas.');
		return metric('Temperatura', num(m.temps[0].c, ' °C'), null, null,
			pairs(m.temps.map(function (t) { return [t.name, num(t.c, ' °C')]; })));
	}

	// ---- opened on demand ----

	function fold(title, hint, body) {
		return el('details', {}, el('summary', {}, el('h3', {}, title), el('span', { class: 'hint' }, hint), icon('open')), body);
	}

	function table(heads, rows) {
		return el('table', {},
			el('thead', {}, el('tr', {}, heads.map(function (h) { return el('th', { scope: 'col' }, h); }))),
			el('tbody', {}, rows.map(function (cells) {
				return el('tr', {}, cells.map(function (c, i) { return i ? el('td', {}, c) : el('th', { scope: 'row' }, c); }));
			})));
	}

	function twoLines(main, small) { return [main, el('small', {}, small)]; }

	function cores(m) {
		const rows = m.cpu.cores.map(function (use, i) { return ['Núcleo ' + (i + 1), [pct(use), meter(use)], num(m.cpu.freqMhz[i], ' MHz', 0)]; });
		return fold('Núcleos', String(m.cpu.cores.length), table(['Núcleo', 'Uso', 'Frequência'], rows));
	}

	function processes(m) {
		const rows = m.processes.map(function (p) {
			return [twoLines(p.name, p.user + ', PID ' + p.pid), num(p.cpuPct, '%'), size(p.memMb)];
		});
		return fold('Processos', m.processes.length ? m.processes[0].name : NO_DATA, table(['Processo', 'CPU', 'Memória'], rows));
	}

	function containers(m) {
		if (!m.containers) return null;
		const running = m.containers.filter(function (c) { return c.state === 'running'; }).length;
		const rows = m.containers.map(function (c) {
			const state = c.state === 'running' ? 'Rodando há ' + span(c.uptimeS) : 'Parado';
			return [twoLines(c.name, state), num(c.cpuPct, '%'), size(c.memMb)];
		});
		return fold('Contêineres', running + ' de ' + m.containers.length + ' rodando', table(['Contêiner', 'CPU', 'Memória'], rows));
	}

	function plugin(m) {
		if (!m.plugin) return null;
		const { battery: b, boot, watchdog } = m.plugin;
		return fold(m.plugin.title, (b.pct === null ? 'Bateria: ' : 'Bateria em ') + pct(b.pct), pairs([
			['Bateria', pct(b.pct) + (b.charging ? ', carregando' : ', sem carregar')],
			['Limite de carga', pct(b.limitPct)],
			['Acima do limite hoje', b.aboveLimitTodayS === 0 ? 'nenhuma vez' : span(b.aboveLimitTodayS)],
			['Potência', num(b.watts, ' W')], ['Tensão', num(b.volts, ' V', 2)],
			['Temperatura da bateria', num(b.tempC, ' °C')], ['Ciclos', num(b.cycles)],
			['Energia usada hoje', num(b.energyTodayWh, ' Wh')],
			['Partição de boot', boot.slot + (boot.markedGood ? ', aprovada' : ', ainda não aprovada')],
			['Watchdog', (watchdog.active ? 'ativo' : 'parado') + ', ' + (watchdog.resets ? plural(watchdog.resets, 'reinício', 'reinícios') : 'nenhum reinício')],
		]));
	}

	function system(m) {
		const s = m.system;
		return fold('Sistema', s.os, pairs([
			['Tipo', m.kindLabel], ['Sistema', s.os], ['Kernel', s.kernel], ['Arquitetura', s.arch],
			[m.online ? 'Ligado há' : 'Estava ligado há', span(s.uptimeS)], ['Última leitura', 'há ' + span(m.lastSeenS)], ['Agente', s.agent],
			['Interface de rede', m.network.iface],
			['Serviços com falha', m.failedServices.length ? m.failedServices.join(', ') : 'nenhum'],
		]));
	}

	function topBar(m) {
		const back = el('button', { class: 'round back', type: 'button', 'aria-label': 'Voltar para a lista' }, icon('back'));
		back.addEventListener('click', closeMachine);
		const level = worst(m);
		return el('header', { class: 'bar' }, back, el('div', { class: 'title' },
			el('h2', { id: 'machine-name', tabindex: '-1' }, m.name),
			el('p', { class: 'state ' + level }, icon(level), stateLine(m))));
	}

	function renderDetail(m) {
		const old = m.online ? null : el('p', { class: 'old' }, 'Os valores abaixo são de ' + span(m.lastSeenS) + ' atrás.');
		detailBox.className = 'detail' + (m.online ? '' : ' stale');
		detailBox.replaceChildren(topBar(m), add(el('div', { class: 'content' }), [
			problemList(m), old,
			el('div', { class: 'main' }, cpu(m), memory(m), network(m)),
			el('div', { class: 'side' }, disks(m), temperature(m),
				el('div', { class: 'folds' }, cores(m), processes(m), containers(m), plugin(m), system(m))),
		]));
	}

	// ---- moving between the two screens ----

	function findMachine(id) { return machines.find(function (m) { return m.id === id; }) || null; }

	function openMachine(id) {
		if (location.hash.slice(1) === id) return;
		history.pushState({ fromList: true }, '', '#' + id);
		show(true);
	}

	// Opened from the list: go back in history. Opened by its address: there is no list to go back to.
	function closeMachine() {
		if (history.state && history.state.fromList) return history.back();
		history.replaceState(null, '', location.pathname + location.search);
		show(true);
	}

	function markCurrent(id) {
		listBox.querySelectorAll('.machine').forEach(function (item) {
			const current = wide.matches && item.dataset.id === id;
			item.classList.toggle('current', current);
			item.querySelector('.open').setAttribute('aria-current', String(current));
		});
	}

	let shown = null;
	let listScroll = 0;

	function show(moveFocus) {
		const asked = findMachine(location.hash.slice(1));
		const machine = asked || (wide.matches ? machines.find(function (m) { return worst(m) === 'crit'; }) || machines[0] : shown);
		const wasOpen = document.body.classList.contains('open-detail');
		if (asked && !wasOpen) listScroll = scrollY;
		document.body.classList.toggle('open-detail', Boolean(asked));
		if (machine && machine !== shown) renderDetail(machine);
		const previous = shown;
		shown = machine;
		markCurrent(machine && machine.id);
		document.title = (asked ? asked.name + ', ' : '') + 'edgegauge';
		drawCharts();
		if (moveFocus && !wide.matches) focusScreen(asked, previous);
	}

	function focusScreen(asked, previous) {
		if (asked) {
			scrollTo(0, 0);
			return document.getElementById('machine-name').focus({ preventScroll: true });
		}
		scrollTo(0, listScroll);
		const item = previous && listBox.querySelector('[data-id="' + previous.id + '"] .open');
		(item || document.getElementById('answer')).focus({ preventScroll: true });
	}

	function renderPeriods() {
		Object.entries(periods).forEach(function ([key, p]) {
			const input = el('input', { type: 'radio', name: 'period', value: key });
			input.checked = key === period;
			input.addEventListener('change', function () { period = key; drawCharts(); });
			periodBox.append(el('label', {}, input, el('span', {}, p.label)));
		});
	}

	// Tab follows what is seen: on the PC the period control sits above the detail, on the phone below the screen.
	function placePeriods() {
		detailBox.parentNode.insertBefore(periodBox, wide.matches ? detailBox : null);
	}

	renderPeriods();
	placePeriods();
	renderList();
	addEventListener('popstate', function () { show(true); });
	wide.addEventListener('change', function () { placePeriods(); show(false); });
	show(false);
})();
