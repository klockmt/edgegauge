import assert from 'node:assert/strict';
import test from 'node:test';
import { failureText, levelOf, pluginTitle, problemViews, targetOf, valueText } from '../problems.js';
import { fixture, sayIn } from './fakes.js';

const en = sayIn('en');
const status = fixture('status-problem');
const views = (problems, of = status) => problemViews({ ...of, problems }, en, 0);
const problem = (more) => ({ level: 'problem', since_s: 60, subject: null, plugin: null, value: null, unit: null, ...more });

test('words each problem of the fixtures with since when and where it shows', () => {
	const [disk, service] = views(status.problems);
	assert.deepEqual([disk.what, disk.why, disk.since, disk.target], ['Disk /', '96% used, 3.8 GB left', 'for 21 min', 'sec-disk-0']);
	assert.deepEqual([service.what, service.why, service.target], ['adguardhome.service', 'The service failed', 'sec-services']);
	const [memory] = views(fixture('status-attention').problems, fixture('status-attention'));
	assert.deepEqual([memory.what, memory.target, memory.level], ['Memory', 'sec-memory', 'attention']);
	assert.match(memory.why, /^13% available, \d/);
});

test('words a plugin item and a failed plugin with the plugin\'s own texts', () => {
	const item = problem({ code: 'plugin_item', section: 'plugins', plugin: 'phone', subject: 'temperature' });
	const failed = problem({ code: 'plugin_failed', section: 'plugins', plugin: 'phone' });
	const timedOut = { ...status, plugins: [{ ...status.plugins[0], failure: 'timeout' }] };
	const [first, second] = views([item, failed], timedOut);
	assert.deepEqual([first.what, first.why, first.target], ['Battery temperature', '33 °C', 'item-0-5']);
	assert.deepEqual([second.what, second.why, second.target], ['Phone', 'It took too long to answer', 'sec-plugin-0']);
});

test('puts problems before things to watch and adds the age to since', () => {
	const list = [problem({ code: 'service_failed', level: 'attention', section: 'services', subject: 'a' }), ...status.problems];
	assert.deepEqual(views(list).map((v) => v.level), ['problem', 'problem', 'attention']);
	assert.equal(problemViews({ ...status, problems: [list[0]] }, en, 120)[0].since, 'for 3 min');
});

test('shows an unknown code, unit, section and level generically', () => {
	const strange = problem({ code: 'fan_stopped', section: 'fans', subject: 'fan1', value: 3, unit: 'rpm', level: 'fatal' });
	const [view] = views([strange]);
	assert.equal(view.what, 'Unknown problem (fan_stopped)');
	assert.equal(view.why, 'fan1, 3.00 rpm');
	assert.equal(view.target, null);
	assert.equal(view.level, 'problem');
	const [bare] = views([problem({ code: 'constructor', section: 'toString' })]);
	assert.deepEqual([bare.why, bare.target], ['Needs attention', null]);
});

test('a problem of a missing plugin or item still has words', () => {
	const [gone] = views([problem({ code: 'plugin_item', section: 'plugins', plugin: 'gone', subject: 'x' })]);
	assert.deepEqual([gone.what, gone.why, gone.target], ['x', 'Reported by ', null]);
});

test('each section leads to its part of the page', () => {
	const at = (section, more = {}) => targetOf({ section, ...more }, status);
	const sections = ['cpu', 'memory', 'network', 'temperatures', 'processes', 'services', 'system'];
	assert.ok(sections.every((section) => at(section)));
	assert.equal(at('disks', { subject: '/gone' }), 'sec-disk-0');
	assert.equal(at('containers'), null);
	assert.equal(targetOf({ section: 'containers' }, fixture('status-attention')), 'sec-containers');
});

test('a value by its type, and a failure by its code', () => {
	assert.equal(valueText({ type: 'boolean', boolean: false }, en.words, en.format), 'no');
	assert.equal(valueText({ type: 'text', text: { en: 'b' } }, en.words, en.format), 'b');
	assert.equal(valueText({ type: 'matrix' }, en.words, en.format), 'cannot be shown');
	assert.equal(valueText(null, en.words, en.format), 'no data');
	assert.equal(failureText('stale', en.words), 'Its figures are too old');
	assert.equal(failureText('cosmic_rays', en.words), 'It could not report');
	assert.equal(pluginTitle({ id: 'phone', title: null }, en.words), 'phone');
	assert.equal(levelOf({ level: 'attention' }), 'attention');
});
