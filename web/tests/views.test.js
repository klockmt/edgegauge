import assert from 'node:assert/strict';
import test from 'node:test';
import { patch } from '../dom.js';
import { ageSeconds, modelOf } from '../model.js';
import { wantedSeries } from '../series.js';
import { detailView } from '../view.js';
import { levelTag, pairs, sectionLevel, worst } from '../view-parts.js';
import { titleView } from '../view-top.js';
import { byId, FakeDocument, fixture, sayIn, textOf, walk } from './fakes.js';

const NO_HISTORY = { state: 'loading', series: new Map(), step: 0 };

function history(period = '1h') {
	const answer = fixture(`history-${period}`);
	return { state: 'ok', series: new Map(answer.series.map((s) => [s.id, s])), step: answer.step_s };
}

function model(status, { language = 'en', held = history(), ageS = 0, failed = false } = {}) {
	const state = { status, answeredAt: status && { mono: 0, wall: 0 }, failed, period: '1h' };
	return modelOf(state, sayIn(language), { mono: ageS * 1000, wall: ageS * 1000 }, held);
}

const view = (status, options) => detailView(model(status, options));
const elements = (tree) => walk(tree).filter((n) => typeof n !== 'string');

test('shows the answer first, then the problems, then every section', () => {
	const tree = view(fixture('status-problem'));
	assert.deepEqual(tree.map((n) => n.attrs.class), ['answer problem', 'problems', 'main', 'side']);
	const ids = ['sec-cpu', 'sec-memory', 'sec-network', 'sec-disk-0', 'sec-temperatures', 'sec-cores', 'sec-processes', 'sec-plugin-0', 'sec-system', 'sec-services'];
	ids.forEach((id) => assert.ok(byId(tree, id), id));
	const [first, second] = elements(tree).map((n) => n.attrs.id).filter((id) => ids.includes(id));
	assert.deepEqual([first, second], ['sec-cpu', 'sec-cores'], 'the cores come right after the CPU');
	assert.equal(byId(tree, 'sec-containers'), undefined);
	assert.match(textOf(byId(tree, 'sec-processes')), /Most CPU: btrfs-cleaner/);
	assert.match(textOf(byId(tree, 'sec-disk-0')), /Problem.*96%/);
});

test('every problem leads to an element that is on the page', () => {
	for (const name of ['problem', 'attention', 'hostile']) {
		const tree = view(fixture(`status-${name}`));
		const targets = elements(tree).map((n) => n.attrs['data-goto']).filter(Boolean);
		assert.ok(targets.length, name);
		targets.forEach((id) => assert.ok(byId(tree, id), `${name}: ${id}`));
	}
});

const factNames = (tree) => elements(tree).filter((n) => n.tag === 'dt').map(textOf);

test('the figures of a section are rows of name and value', () => {
	const tree = view(fixture('status-ok'));
	assert.deepEqual(factNames(byId(tree, 'sec-cpu')), ['Temperature']);
	assert.deepEqual(factNames(byId(tree, 'sec-memory')), ['In use', 'Available', 'Swap']);
	assert.deepEqual(factNames(byId(tree, 'sec-disk-0')), ['In use', 'Free', 'Reading', 'Writing']);
	assert.match(textOf(byId(tree, 'sec-memory')), /In use 1\.0 GB of 3\.5 GB/);
});

test('a row with nothing read says "no data" once', () => {
	const tree = view(fixture('status-nulls'), { held: NO_HISTORY });
	assert.match(textOf(byId(tree, 'sec-cpu')), /Temperature no data$/);
	assert.match(textOf(byId(tree, 'sec-memory')), /In use no data Available no data Swap no data$/);
});

test('containers show only where there are any', () => {
	assert.match(textOf(byId(view(fixture('status-attention')), 'sec-containers')), /2 of 3 running/);
});

test('nulls read "no data", with no chart, no zero and no "all is well"', () => {
	const tree = view(fixture('status-nulls'), { held: NO_HISTORY });
	const text = textOf(tree);
	assert.match(text, /Cannot tell if all is well/);
	assert.doesNotMatch(text, /All is well|\b0(%| MB| GB| °C)/);
	assert.deepEqual(elements(tree).filter((n) => n.key?.endsWith('-chart')), []);
});

test('a figure that was read with no history yet says it is being collected', () => {
	const empty = { state: 'ok', series: new Map(), step: 60 };
	const text = textOf(byId(view(fixture('status-first-run'), { held: empty }), 'sec-cpu'));
	assert.match(text, /History is still being collected\./);
	for (const [state, note] of [['loading', /Loading/], ['failed', /could not be read/], ['unavailable', /keeps no history/]]) {
		const held = { ...NO_HISTORY, state };
		assert.match(textOf(byId(view(fixture('status-ok'), { held }), 'sec-cpu')), note, state);
	}
});

test('charts have the range as text and say since when they cover', () => {
	const held = history();
	held.series.get('cpu.usage_pct').mean.fill(null, 0, 30);
	const cpu = byId(view(fixture('status-ok'), { held }), 'sec-cpu');
	const plot = elements(cpu).find((n) => n.tag === 'svg' && n.attrs.role === 'img');
	assert.match(plot.attrs['aria-label'], /^CPU, last 1 h: from \d+% to \d+%$/);
	assert.match(textOf(cpu), /ranged \d+% to \d+%/);
	assert.match(textOf(cpu), /History covers only the last 30 min\./);
});

test('a chart appears once its series is recorded, and only one that is not mirrored gets a band', () => {
	const status = fixture('status-ok');
	const column = [1e9, 2e9, 3e9];
	const drawn = (section, id) => {
		const held = { state: 'ok', series: new Map([[id, { id, mean: column, min: column, max: column }]]), step: 900 };
		const paths = elements(byId(view(status, { held }), section)).filter((n) => n.tag === 'path' && n.attrs.class);
		return paths.map((n) => n.attrs.class);
	};
	assert.deepEqual(drawn('sec-memory', 'memory.used_bytes'), ['off', 'guide', 'spread', 'line line-0']);
	assert.deepEqual(drawn('sec-disk-0', wantedSeries(status).at(-1)), ['off', 'guide', 'line line-1']);
});

test('charts up to 100 have guides at 20, 40, 60 and 80, the mirrored ones at 0', () => {
	const tree = view(fixture('status-ok'));
	const labels = (id) => elements(byId(tree, id)).filter((n) => n.attrs.class === 'guide-label').map(textOf);
	for (const id of ['sec-cpu', 'sec-memory']) assert.deepEqual(labels(id), ['80%', '60%', '40%', '20%'], id);
	assert.deepEqual(labels('sec-temperatures'), ['80°', '60°', '40°', '20°']);
	for (const id of ['sec-network', 'sec-disk-0']) assert.deepEqual(labels(id), ['0'], id);
});

test('what is sent or written hangs from the middle, below what is received or read', () => {
	const tree = view(fixture('status-ok'));
	const rows = (id, at) => {
		const path = elements(byId(tree, id)).find((n) => n.attrs.class === `line line-${at}`);
		return [...path.attrs.d.matchAll(/ (\d+)\.5h/g)].map((m) => Number(m[1]));
	};
	for (const id of ['sec-network', 'sec-disk-0']) {
		assert.ok(Math.max(...rows(id, 0)) <= 13, id);
		assert.ok(Math.min(...rows(id, 1)) >= 15, `${id}: row 14 is the zero`);
	}
});

test('old figures keep their problems and end the chart at the last reading', () => {
	const old = model(fixture('status-problem'), { ageS: 540, failed: true });
	assert.ok(old.old);
	const text = textOf(detailView(old));
	assert.match(text, /The agent is not answering/);
	assert.match(text, /last reading, 9 min ago/);
	assert.match(textOf(titleView(old)), /moto-g60 No answer for 9 min/);
	assert.match(textOf(byId(detailView(old), 'sec-system')), /Was up for/);
});

test('the pixel by the age tells whether answers come', () => {
	const contact = (status, options) => titleView(model(status, options))[1].attrs.class;
	const status = fixture('status-problem');
	assert.equal(contact(status), 'state live');
	assert.equal(contact(status, { ageS: 4, failed: true }), 'state live');
	assert.equal(contact(status, { ageS: 5, failed: true }), 'state lost');
	assert.equal(contact(status, { ageS: 60 }), 'state waiting');
	assert.equal(contact(null), 'state waiting');
	assert.equal(contact(null, { failed: true }), 'state lost');
});

test('before the first answer there is a sentence over still grey lines', () => {
	const loading = view(null);
	assert.equal(textOf(loading), 'Asking the agent for its figures…');
	assert.equal(loading[1].attrs.class, 'ghost');
	assert.equal(view(null, { failed: true }).length, 1);
	assert.equal(textOf(titleView(model(null))), 'edgegauge Connecting…');
});

test('speaks Portuguese throughout', () => {
	const text = textOf(view(fixture('status-problem'), { language: 'pt-BR' }));
	assert.match(text, /2 problemas/);
	assert.match(text, /Partição de boot/);
	assert.doesNotMatch(text, /\b(problems|Memory|Network|History)\b/);
});

test('hostile names are only ever text', () => {
	const status = fixture('status-hostile');
	const document = new FakeDocument();
	patch(document.body, view(status));
	const made = (node) => (node.localName ? [node, ...node.childNodes.flatMap(made)] : []);
	const all = made(document.body);
	const tags = new Set(all.map((n) => n.localName));
	for (const tag of ['img', 'script', 'b', 'i', 'a']) assert.equal(tags.has(tag) && tag !== 'b', false, tag);
	const attributes = new Set(all.flatMap((n) => [...n.attributes.keys()]));
	for (const name of attributes) assert.doesNotMatch(name, /^on|^style|^src|^href/);
	const text = textOf(view(status));
	for (const name of [status.disks[0].mount, status.processes[0].name, status.failed_services[0], status.containers[0].name]) {
		assert.ok(text.includes(name), name);
	}
});

test('takes a plugin it knows nothing about', () => {
	const status = fixture('status-ok');
	const label = { en: 'Fan', 'pt-BR': 'Ventoinha' };
	const items = [{ id: 'speed', label, value: { type: 'number', number: 900, unit: 'rpm' }, state: 'problem' }];
	status.plugins = [{ id: 'fan', title: null, failure: null, items }, { id: 'gone', title: label, failure: 'exit_status', items: [] }];
	const tree = view(status);
	assert.match(textOf(byId(tree, 'sec-plugin-0')), /fan .*Problem.*Fan: 900\.00 rpm/);
	assert.match(textOf(byId(tree, 'sec-plugin-1')), /could not start/);
});

test('the age since an answer is the larger of the two clocks', () => {
	assert.equal(ageSeconds(null, { mono: 9, wall: 9 }), 0);
	assert.equal(ageSeconds({ mono: 0, wall: 0 }, { mono: 4000, wall: 9000 }), 9);
	assert.equal(ageSeconds({ mono: 0, wall: 60000 }, { mono: 4000, wall: 0 }), 4);
});

test('the parts give the worst level, its word and name and value rows', () => {
	assert.equal(worst(['ok', 'attention', 'problem']), 'problem');
	assert.equal(worst(['ok', 'constructor']), null);
	assert.equal(levelTag(null, sayIn('en').words), null);
	assert.equal(textOf(levelTag('attention', sayIn('en').words)), 'Attention');
	const problem = model(fixture('status-problem'));
	assert.equal(sectionLevel(problem, 'disks'), 'problem');
	assert.equal(sectionLevel(problem, 'disks', (p) => p.subject === '/other'), null);
	const rows = pairs([{ name: 'a', value: '1', id: 'row', level: 'problem' }], sayIn('en').words);
	assert.equal(textOf(rows), 'a 1 Problem');
});

test('a section with a problem shows its sign once, with the word', () => {
	const tree = view(fixture('status-problem'));
	const disk = byId(tree, 'sec-disk-0');
	const signs = elements(disk).filter((n) => n.attrs.class?.startsWith('icon'));
	assert.equal(signs.length, 1);
	assert.equal(textOf(disk).match(/Problem/g).length, 1);
});

test('says once that the cores give no frequency, and leaves the column out', () => {
	const status = fixture('status-ok');
	assert.match(textOf(byId(view(status), 'sec-cores')), /Frequency/);
	status.cpu.cores.forEach((core) => (core.frequency_mhz = null));
	const text = textOf(byId(view(status), 'sec-cores'));
	assert.equal(text.match(/does not report the frequency/g).length, 1);
	assert.doesNotMatch(text, /no data|Frequency/);
});

test('the closed cores say how many they are and from what to what frequency they run', () => {
	const status = fixture('status-ok');
	const hint = (...mhz) => {
		status.cpu.cores = mhz.map((frequency_mhz, index) => ({ index, usage_pct: 1, frequency_mhz }));
		return textOf(elements(byId(view(status), 'sec-cores')).find((n) => n.attrs.class === 'hint'));
	};
	assert.match(hint(2304, 768, null), /^3 · 768 – 2,304\sMHz$/);
	assert.match(hint(768, 768), /^2 · 768\sMHz$/);
	assert.equal(hint(null, null), '2');
});

test('names the kind of machine', () => {
	const status = fixture('status-ok');
	const said = (kind) => {
		status.machine.kind = kind;
		return textOf(byId(view(status), 'sec-system'));
	};
	assert.match(said('laptop'), /Laptop/);
	assert.match(said('desktop'), /Desktop/);
	assert.match(said('phone'), /Phone/);
	assert.match(said('a newer one'), /Server/);
});
