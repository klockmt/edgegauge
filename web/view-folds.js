// What is opened on demand: cores, partitions, processes, containers, each plugin and the system.
import { h } from './dom.js';
import { isNumber } from './format.js';
import { branches } from './partitions.js';
import { failureText, pluginTitle, valueText } from './problems.js';
import { icon, levelTag, pairs, sectionLevel, worst } from './view-parts.js';
import { interfaceKind } from './view-metrics.js';

const TYPES = { phone: 'typePhone', laptop: 'typeLaptop', desktop: 'typeDesktop' };

function fold(model, { id, title, hint, level = null }, ...body) {
	return h(
		'details',
		{ key: id, id },
		h(
			'summary',
			null,
			h('h2', null, title),
			h('span', { class: 'hint' }, levelTag(level, model.say.words), h('span', null, hint)),
			icon('open'),
		),
		body,
	);
}

/** `heads` name the columns; the first cell of each row names it. */
function table(heads, rows, name = null) {
	const cell = (content, at) => h(at ? 'td' : 'th', at ? null : { scope: 'row' }, content);
	return h(
		'table',
		{ class: name },
		h('thead', null, h('tr', null, heads.map((name) => h('th', { scope: 'col' }, name)))),
		h('tbody', null, rows.map((cells) => h('tr', null, cells.map(cell)))),
	);
}

const twoLines = (main, small) => [h('span', null, main), h('small', null, small)];

const bar = (value) =>
	h('span', { class: 'meter', 'aria-hidden': 'true' }, h('span', { width: `${isNumber(value) ? Math.min(Math.max(value, 0), 100) : 0}%` }));

// How full it is stands beside the mount that the agent measured.
function mountsOf(device, status, { words, format }) {
	const disk = (mount) => (status.disks ?? []).find((d) => d.mount === mount);
	const text = (mount) => (disk(mount) ? `${mount} ${format.percent(disk(mount).used_pct)}` : mount);
	return [...device.mounts.map(text), device.swap ? words.t('swap') : null].filter(Boolean);
}

function partitionRows(model) {
	const { format } = model.say;
	const line = (text) => h('span', null, text);
	return branches(model.partitions.devices).map((d) => [
		[h('span', { class: 'lead', 'aria-hidden': 'true' }, d.lead), d.name],
		format.size(d.size_bytes),
		d.kind,
		mountsOf(d, model.status, model.say).map(line),
	]);
}

/** Every disk and partition, as `lsblk` lists them; asked for once it is opened. */
export function partitionsFold(model) {
	const { words } = model.say;
	const { state, devices } = model.partitions;
	const waiting = { loading: 'partitionsLoading', failed: 'partitionsFailed', ok: 'noData' };
	const heads = ['device', 'size', 'kind', 'mountedOn'].map((key) => words.t(key));
	const body = devices ? table(heads, partitionRows(model), 'tree') : h('p', { class: 'note' }, words.t(waiting[state]));
	return fold(model, { id: 'sec-partitions', title: words.t('partitions'), hint: '' }, body);
}

/** The slowest and the fastest core of now: "1,106 – 2,395 MHz", or one figure when they are alike. */
function frequencyRange(cores, format) {
	const known = cores.map((c) => c.frequency_mhz).filter(isNumber);
	if (!known.length) return '';
	const [low, high] = [Math.min(...known), Math.max(...known)].map(format.frequency);
	return low === high ? low : `${low.replace(/\sMHz$/, '')} – ${high}`;
}

export function coresFold(model) {
	const { words, format } = model.say;
	const cores = model.status.cpu.cores;
	// A virtual machine's kernel gives none: said once, not on every row.
	const timed = cores?.some((c) => isNumber(c.frequency_mhz));
	const row = (c) => [
		words.t('coreNamed', { n: c.index }),
		[h('span', null, format.percent(c.usage_pct)), bar(c.usage_pct)],
		...(timed ? [format.frequency(c.frequency_mhz)] : []),
	];
	const heads = [words.t('core'), words.t('use'), ...(timed ? [words.t('frequency')] : [])];
	const note = timed ? null : h('p', { class: 'note' }, words.t('noFrequency'));
	const body = cores?.length ? [note, table(heads, cores.map(row))] : null;
	const hint = cores ? [cores.length, frequencyRange(cores, format)].filter(Boolean).join(' · ') : words.t('noData');
	return fold(model, { id: 'sec-cores', title: words.t('cores'), hint }, body);
}

export function processesFold(model) {
	const { words, format } = model.say;
	const list = model.status.processes;
	const row = (p) => [
		twoLines(p.name, p.user === null ? words.t('processNoUser', { pid: p.pid }) : words.t('processDetail', { user: p.user, pid: p.pid })),
		format.share(p.cpu_pct),
		format.size(p.memory_bytes),
	];
	const known = list?.length && isNumber(list[0].cpu_pct);
	const hint = known ? words.t('mostCpu', { name: list[0].name }) : words.t('noData');
	const heads = [words.t('process'), words.t('cpu'), words.t('memory')];
	const empty = h('p', { class: 'note' }, words.t(list ? 'noProcesses' : 'noData'));
	const attrs = { id: 'sec-processes', title: words.t('processes'), hint, level: sectionLevel(model, 'processes') };
	return fold(model, attrs, list?.length ? table(heads, list.map(row)) : empty);
}

function containerState(c, { words, format }) {
	if (c.state === 'running') {
		return isNumber(c.uptime_s) ? words.t('runningFor', { age: format.duration(c.uptime_s) }) : words.t('running');
	}
	if (c.state === 'stopped') return words.t('stopped');
	return words.t(c.state === null ? 'noData' : 'otherState');
}

/** Only where there are containers. */
export function containersFold(model) {
	const { words, format } = model.say;
	const list = model.status.containers;
	if (!list?.length) return null;
	const running = list.filter((c) => c.state === 'running').length;
	const row = (c) => [twoLines(c.name, containerState(c, model.say)), format.share(c.cpu_pct), format.size(c.memory_bytes)];
	const hint = words.t('containersRunning', { running, total: list.length });
	const attrs = { id: 'sec-containers', title: words.t('containers'), hint, level: sectionLevel(model, 'containers') };
	return fold(model, attrs, table([words.t('container'), words.t('cpu'), words.t('memory')], list.map(row)));
}

function itemRows(model, plugin, at) {
	const { words, format } = model.say;
	return plugin.items.map((item, i) => ({
		id: `item-${at}-${i}`,
		name: words.localized(item.label),
		value: valueText(item.value, words, format),
		level: worst([item.state]),
	}));
}

function pluginHint(plugin, rows, words) {
	if (plugin.failure) return failureText(plugin.failure, words);
	const first = rows.find((_, i) => plugin.items[i].value);
	if (!first) return words.t(rows.length ? 'noData' : 'pluginEmpty');
	return words.t('pluginHint', { label: first.name, value: first.value });
}

function pluginFold(model, plugin, at) {
	const { words } = model.say;
	const rows = itemRows(model, plugin, at);
	const failed = plugin.failure ? h('p', { class: 'note' }, failureText(plugin.failure, words)) : null;
	const level = worst([...rows.map((r) => r.level), sectionLevel(model, 'plugins', (p) => p.plugin === plugin.id)]);
	const attrs = { id: `sec-plugin-${at}`, title: pluginTitle(plugin, words), hint: pluginHint(plugin, rows, words), level };
	return fold(model, attrs, failed, rows.length ? pairs(rows, words) : null);
}

export const pluginFolds = (model) => model.status.plugins.map((plugin, at) => pluginFold(model, plugin, at));

function servicesText(failed, words) {
	if (!failed) return words.t('noData');
	return failed.length ? failed.join(', ') : words.t('noneFailed');
}

function systemRows(model) {
	const { status, say, old } = model;
	const { words, format } = say;
	const { machine, time, network, failed_services: failed } = status;
	const text = (value) => value ?? words.t('noData');
	const clock = { true: 'clockSynced', false: 'clockNotSynced' }[time?.clock_synchronised] ?? 'noData';
	const interfaces = network?.map((i) => `${i.name} (${interfaceKind(i.kind, words)})`).join(', ');
	const services = { id: 'sec-services', name: words.t('failedServices'), value: servicesText(failed, words) };
	return [
		{ name: words.t('type'), value: words.t(TYPES[machine.kind] ?? 'typeServer') },
		{ name: words.t('operatingSystem'), value: text(machine.os) },
		{ name: words.t('kernel'), value: text(machine.kernel) },
		{ name: words.t('architecture'), value: text(machine.arch) },
		{ name: words.t(old ? 'wasUpFor' : 'upFor'), value: format.duration(machine.uptime_s) },
		{ name: words.t('agentVersion'), value: text(status.agent_version) },
		{ name: words.t('clock'), value: words.t(clock) },
		{ name: words.t('interfaces'), value: interfaces || words.t('noData') },
		{ ...services, level: sectionLevel(model, 'services') },
	];
}

export function systemFold(model) {
	const { words } = model.say;
	const level = worst([sectionLevel(model, 'services'), sectionLevel(model, 'system')]);
	const hint = model.status.machine.os ?? words.t('noData');
	return fold(model, { id: 'sec-system', title: words.t('system'), hint, level }, pairs(systemRows(model), words));
}
