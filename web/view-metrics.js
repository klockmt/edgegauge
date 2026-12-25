// CPU, memory, network, disks and temperature: the figures that are always open.
import { h } from './dom.js';
import { isNumber } from './format.js';
import { splitSensors } from './sensors.js';
import { diskSeries, shownDisks } from './series.js';
import { chartView } from './view-chart.js';
import { icon, levelTag, pairs, sectionLevel } from './view-parts.js';

// The sign and its word sit by the title; the figure only takes the level's colour.
function head(id, title, figure, level, words) {
	return h(
		'div',
		{ class: level ? `head ${level}` : 'head' },
		h('h2', { id: `${id}-title` }, title),
		levelTag(level, words),
		figure === null ? null : h('p', { class: 'value' }, figure),
	);
}

function metric(model, { id, title, figure, level = null }, ...body) {
	const attrs = { key: id, id, class: 'metric', tabindex: '-1', 'aria-labelledby': `${id}-title` };
	return h('section', attrs, head(id, title, figure, level, model.say.words), body);
}

function cpuFacts(cpu, { words, format }) {
	return [{ name: words.t('temperature'), value: format.temperature(cpu.temperature_c) }];
}

export function cpuView(model) {
	const { cpu } = model.status;
	const { words, format } = model.say;
	const title = words.t('cpu');
	const spec = { id: 'sec-cpu', title, current: cpu.usage_pct, format: format.percent, top: 100, guide: format.percent };
	return metric(
		model,
		{ id: 'sec-cpu', title, figure: format.percent(cpu.usage_pct), level: sectionLevel(model, 'cpu') },
		pairs(cpuFacts(cpu, model.say), words),
		chartView({ ...spec, lines: [{ series: 'cpu.usage_pct' }] }, model),
	);
}

const shareOf = (used, whole) => (isNumber(used) && whole > 0 ? (used / whole) * 100 : null);

function usedOf(used, total, { words, format }) {
	if (![used, total].some(isNumber)) return words.t('noData');
	return words.t('usedOf', { used: format.size(used), total: format.size(total) });
}

const memoryFacts = (memory, say) => [
	{ name: say.words.t('inUse'), value: usedOf(memory.used_bytes, memory.total_bytes, say) },
	{ name: say.words.t('available'), value: say.format.size(memory.available_bytes) },
	{ name: say.words.t('swap'), value: usedOf(memory.swap_used_bytes, memory.swap_total_bytes, say) },
];

export function memoryView(model) {
	const { memory } = model.status;
	const { words, format } = model.say;
	const current = shareOf(memory.used_bytes, memory.total_bytes);
	const title = words.t('memory');
	const scale = (bytes) => shareOf(bytes, memory.total_bytes);
	const spec = { id: 'sec-memory', title, current, format: format.percent, top: 100, guide: format.percent, scale };
	return metric(
		model,
		{ id: 'sec-memory', title, figure: format.percent(current), level: sectionLevel(model, 'memory') },
		pairs(memoryFacts(memory, model.say), words),
		memory.total_bytes > 0 ? chartView({ ...spec, lines: [{ series: 'memory.used_bytes' }] }, model) : null,
	);
}

const KINDS = { ethernet: 'kindEthernet', wifi: 'kindWifi', cellular: 'kindCellular' };

export const interfaceKind = (kind, words) => words.t(Object.hasOwn(KINDS, kind) ? KINDS[kind] : 'kindOther');

// The key of a mirrored chart: what rises and what hangs, each `{ name, value }` as it is now.
function legend(...ways) {
	const entry = ({ name, value }, at) => h('div', null, h('dt', { class: `key-${at}` }, name), h('dd', null, value));
	return h('dl', { class: 'legend' }, ways.map(entry));
}

function networkLegend(first, { words, format }) {
	return legend(
		{ name: words.t('receiving'), value: format.bitRate(first.rx_bytes_per_s, `rx ${first.name}`) },
		{ name: words.t('sending'), value: format.bitRate(first.tx_bytes_per_s, `tx ${first.name}`) },
	);
}

function networkChart(model, first) {
	const { words, format } = model.say;
	const lines = [
		{ series: 'network.rx_bytes_per_s', name: words.t('receiving') },
		{ series: 'network.tx_bytes_per_s', name: words.t('sending') },
	];
	const current = first.rx_bytes_per_s ?? first.tx_bytes_per_s;
	// A quiet hour still has a scale of at least 1 kbit/s.
	const spec = { id: 'sec-network', title: words.t('network'), current, format: format.bitRate, floor: 125, mirrored: true };
	return chartView({ ...spec, lines }, model);
}

// The interfaces after the first have no history: their rates as they are.
function others(rest, { words, format }) {
	const rate = (i) => `↓ ${format.bitRate(i.rx_bytes_per_s, `rx ${i.name}`)}, ↑ ${format.bitRate(i.tx_bytes_per_s, `tx ${i.name}`)}`;
	const row = (i) => ({ name: i.name, value: rate(i) });
	return rest.length ? pairs(rest.map(row), words) : null;
}

export function networkView(model) {
	const { words } = model.say;
	const all = model.status.network;
	const id = 'sec-network';
	const title = words.t('network');
	const level = sectionLevel(model, 'network');
	if (!all?.length) {
		const text = words.t(all ? 'noInterface' : 'noData');
		return metric(model, { id, title, figure: null, level }, h('p', null, text));
	}
	const [first, ...rest] = all;
	return metric(
		model,
		{ id, title, figure: null, level },
		h('p', null, `${interfaceKind(first.kind, words)}, ${first.name}`),
		networkLegend(first, model.say),
		networkChart(model, first),
		others(rest, model.say),
	);
}

function meter(value, level) {
	const fill = h('span', { width: `${isNumber(value) ? Math.min(Math.max(value, 0), 100) : 0}%` });
	return h('span', { class: level ? `meter ${level}` : 'meter', 'aria-hidden': 'true' }, fill);
}

const diskFacts = (disk, say) => [
	{ name: say.words.t('inUse'), value: usedOf(disk.used_bytes, disk.total_bytes, say) },
	{ name: say.words.t('free'), value: say.format.size(disk.available_bytes) },
];

function diskLegend(disk, { words, format }) {
	return legend(
		{ name: words.t('reading'), value: format.byteRate(disk.read_bytes_per_s, `read ${disk.mount}`) },
		{ name: words.t('writing'), value: format.byteRate(disk.write_bytes_per_s, `write ${disk.mount}`) },
	);
}

function diskChart(model, disk, id) {
	const { words, format } = model.say;
	const names = [words.t('reading'), words.t('writing')];
	const lines = diskSeries(disk.mount).map((series, at) => ({ series, name: names[at] }));
	const current = disk.read_bytes_per_s ?? disk.write_bytes_per_s;
	const title = words.t('diskNamed', { mount: disk.mount });
	// A quiet hour still has a scale of at least 1 kB/s.
	return chartView({ id, title, current, format: format.byteRate, floor: 1000, mirrored: true, lines }, model);
}

function diskBody(model, disk, id, level) {
	return [
		meter(disk.used_pct, level),
		pairs(diskFacts(disk, model.say), model.say.words),
		diskLegend(disk, model.say),
		diskChart(model, disk, id),
	];
}

export function disksView(model) {
	const { words, format } = model.say;
	const disks = model.status.disks;
	if (!disks?.length) {
		const text = words.t(disks ? 'noDisks' : 'noData');
		const level = sectionLevel(model, 'disks');
		return [metric(model, { id: 'sec-disk-0', title: words.t('disk'), figure: null, level }, h('p', null, text))];
	}
	return shownDisks(model.status).map(({ disk, at }) => {
		const id = `sec-disk-${at}`;
		const level = sectionLevel(model, 'disks', (p) => p.subject === disk.mount);
		const title = words.t('diskNamed', { mount: disk.mount });
		const figure = format.percent(disk.used_pct);
		return metric(model, { id, title, figure, level }, diskBody(model, disk, id, level));
	});
}

const SENSORS = { cpu: 'sensorCpu', memory: 'sensorMemory', storage: 'sensorStorage', battery: 'sensorBattery', charger: 'sensorCharger' };

// The hottest of each kind under that kind's word; the others, folded, under the kernel's names.
function sensorList(sensors, { words, format }) {
	const { shown, rest } = splitSensors(sensors);
	const row = (name, s) => ({ name, value: format.temperature(s.temperature_c) });
	const named = shown.map((s) => row(words.t(SENSORS[s.kind]), s));
	const count = words.t(named.length ? 'moreSensors' : 'allSensors', { n: rest.length });
	const summary = h('summary', null, h('span', null, count), icon('open'));
	const others = pairs(rest.map((s) => row(s.name, s)), words);
	return [named.length ? pairs(named, words) : null, rest.length ? h('details', { key: 'more', class: 'more' }, summary, others) : null];
}

export function temperatureView(model) {
	const { words, format } = model.say;
	const { temperatures: sensors, cpu } = model.status;
	const id = 'sec-temperatures';
	const title = words.t('temperature');
	const level = sectionLevel(model, 'temperatures');
	if (!sensors?.length) {
		const figure = sensors ? null : words.t('noData');
		return metric(model, { id, title, figure, level }, sensors ? h('p', null, words.t('noSensors')) : null);
	}
	const spec = { id, title, current: cpu.temperature_c, format: format.temperature, top: 100, guide: (value) => `${value}°` };
	// Without a processor sensor there is no headline figure: each sensor says its own below.
	const figure = isNumber(cpu.temperature_c) ? format.temperature(cpu.temperature_c) : null;
	return metric(
		model,
		{ id, title, figure, level },
		sensorList(sensors, model.say),
		chartView({ ...spec, lines: [{ series: 'cpu.temperature_c' }] }, model),
	);
}
