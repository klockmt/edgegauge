import assert from 'node:assert/strict';
import test from 'node:test';
import { ageLine, healthOf, missingFigures, STALE_AFTER_S } from '../health.js';
import { fixture, sayIn } from './fakes.js';

const en = sayIn('en');
const pt = sayIn('pt-BR');
const answered = (status, more = {}) => healthOf({ status, ageS: 0, failed: false, ...more }, en);
const changed = (change) => {
	const status = fixture('status-ok');
	change(status);
	return status;
};

test('says all is well only for a fresh, complete, quiet status', () => {
	assert.equal(answered(fixture('status-ok')).title, 'All is well');
	assert.equal(healthOf({ status: fixture('status-ok'), ageS: 0, failed: false }, pt).title, 'Tudo certo');
});

test('counts problems and things to watch', () => {
	assert.equal(answered(fixture('status-problem')).title, '2 problems');
	assert.equal(answered(fixture('status-attention')).title, '1 thing to watch');
	const both = changed((s) => (s.problems = [{ level: 'problem' }, { level: 'attention' }, { level: 'brand_new' }]));
	assert.equal(answered(both).title, '2 problems and 1 thing to watch');
	assert.equal(answered(both).level, 'problem');
});

test('never says all is well with a figure that matters unread', () => {
	const changes = [
		(s) => (s.cpu.usage_pct = null),
		(s) => (s.cpu.temperature_c = null),
		(s) => (s.memory.available_bytes = null),
		(s) => (s.memory.total_bytes = null),
		(s) => (s.disks = null),
		(s) => (s.disks[0].used_pct = null),
		(s) => (s.network = null),
		(s) => (s.temperatures = null),
		(s) => (s.failed_services = null),
		(s) => (s.plugins[0].failure = 'timeout'),
		(s) => s.plugins[0].items.forEach((i) => (i.value = null)),
	];
	for (const change of changes) {
		assert.equal(answered(changed(change)).kind, 'unknown', change.toString());
	}
	assert.equal(answered(fixture('status-nulls')).title, 'Cannot tell if all is well');
});

test('names what is missing', () => {
	const status = changed((s) => Object.assign(s, { failed_services: null, disks: null }));
	assert.deepEqual(missingFigures(status, en.words), ['disk', 'services']);
	assert.equal(answered(status).lead, 'No data for: disk and services.');
});

test('a machine without sensors or a plugin figure can still be well', () => {
	const status = changed((s) => {
		s.temperatures = [];
		s.cpu.temperature_c = null;
		s.plugins[0].items[0].value = null;
	});
	assert.equal(answered(status).kind, 'ok');
});

test('a state that is not ok is never hidden by an empty list', () => {
	for (const state of ['attention', 'problem', 'brand_new']) {
		const health = answered(changed((s) => (s.state = state)));
		assert.equal(health.title, 'Something asks for attention', state);
		assert.notEqual(health.level, 'ok', state);
	}
});

test('old figures say their age and what was wrong, not that all is well', () => {
	const old = answered(fixture('status-ok'), { ageS: 540, failed: true });
	assert.equal(old.title, 'The agent is not answering');
	assert.match(old.lead, /from 9 min ago/);
	const problems = answered(fixture('status-problem'), { ageS: STALE_AFTER_S, failed: true });
	assert.match(problems.lead, /At the last answer: 2 problems\./);
	assert.equal(answered(fixture('status-ok'), { ageS: 60 }).title, 'Asking the agent again…');
});

test('before the first answer it is loading, then silent', () => {
	assert.equal(answered(null).kind, 'loading');
	assert.equal(answered(null, { failed: true }).kind, 'silent');
});

test('the age of the figures is always said', () => {
	const line = (more) => ageLine({ status: {}, ageS: 0, failed: false, ...more }, en);
	assert.equal(line({}), 'Updated just now');
	assert.equal(line({ ageS: 3 }), 'Updated 3 s ago');
	assert.equal(line({ ageS: 540, failed: true }), 'No answer for 9 min');
	assert.equal(line({ ageS: 540 }), 'Updating…');
	assert.equal(line({ status: null }), 'Connecting…');
	assert.equal(line({ status: null, failed: true }), 'No answer yet');
});
