// What talks to the agent: the answer's shape, the poll and the history.
import assert from 'node:assert/strict';
import test from 'node:test';
import { fetchJson, readStatus } from '../agent.js';
import { createHistory, createHold } from '../history.js';
import { createPoller } from '../poll.js';
import { historyUrls, MAX_SERIES, wantedSeries } from '../series.js';
import { FakeTimers, fixture, settled } from './fakes.js';

class FakeResponse {
	constructor(status, body) {
		Object.assign(this, { status, ok: status === 200, body });
	}

	async json() {
		return JSON.parse(this.body);
	}
}

/** Answers after `delayMs` of fake time, or never; counts what is in flight. */
class FakeAgent {
	constructor(timers, delayMs) {
		Object.assign(this, { timers, delayMs, asked: 0, open: 0, mostOpen: 0, signals: [] });
		this.results = [];
		this.failures = [];
	}

	request = (signal) => {
		this.asked += 1;
		this.mostOpen = Math.max(this.mostOpen, ++this.open);
		this.signals.push(signal);
		signal.addEventListener('abort', () => (this.open -= 1), { once: true });
		return new Promise((resolve) => {
			if (this.delayMs === Infinity) return;
			this.timers.setTimeout(() => {
				this.open -= 1;
				resolve(this.asked);
			}, this.delayMs);
		});
	};

	poller() {
		const hear = { onResult: (r) => this.results.push(r), onFailure: (e) => this.failures.push(e) };
		return createPoller({ request: this.request, ...hear, timers: this.timers });
	}
}

/** A history that answers each asked series with one point, or fails with an HTTP status. */
class FakeHistorySource {
	constructor() {
		this.asked = [];
		this.failWith = null;
	}

	fetchJson = async (url) => {
		this.asked.push(url);
		if (this.failWith) throw Object.assign(new Error('refused'), { status: this.failWith });
		const ids = new URL(url, 'http://agent').searchParams.getAll('series');
		return { step_s: 60, series: ids.map((id) => ({ id, mean: [1], min: [1], max: [1] })) };
	};
}

test('a strange or failed answer is an error, never figures', async () => {
	const answer = (status, body) => fetchJson('api/v1/status', undefined, async () => new FakeResponse(status, body));
	assert.deepEqual(await answer(200, '{"a":1}'), { a: 1 });
	await assert.rejects(answer(403, ''), { status: 403, message: /HTTP 403, expected 200/ });
	await assert.rejects(answer(200, '<html>'), SyntaxError);
	const ok = fixture('status-ok');
	assert.equal(readStatus(ok), ok);
	for (const body of [null, {}, { ...ok, schema: 'edgegauge.status/v2' }, { ...ok, problems: null }, { ...ok, cpu: 1 }]) {
		assert.throws(() => readStatus(body), /expected edgegauge.status\/v1/);
	}
});

test('asks once a second', async () => {
	const timers = new FakeTimers();
	const agent = new FakeAgent(timers, 10);
	agent.poller().start();
	await timers.pass(3500);
	assert.equal(agent.asked, 4);
	assert.equal(agent.results.length, 4);
});

test('a slow request does not pile up', async () => {
	const timers = new FakeTimers();
	const agent = new FakeAgent(timers, 2500);
	agent.poller().start();
	await timers.pass(9000);
	assert.equal(agent.mostOpen, 1);
	assert.equal(agent.asked, 4);
});

test('gives up a request that never answers, and asks again', async () => {
	const timers = new FakeTimers();
	const agent = new FakeAgent(timers, Infinity);
	agent.poller().start();
	await timers.pass(11000);
	assert.equal(agent.failures.length, 2);
	assert.equal(agent.asked, 3);
	assert.equal(agent.mostOpen, 1);
	assert.ok(agent.signals[0].aborted);
});

test('stops at once, drops what is in flight and starts again', async () => {
	const timers = new FakeTimers();
	const agent = new FakeAgent(timers, 500);
	const poller = agent.poller();
	poller.start();
	await timers.pass(100);
	poller.stop();
	await timers.pass(10000);
	assert.deepEqual([agent.asked, agent.results.length, agent.failures.length], [1, 0, 0]);
	poller.start();
	await timers.pass(600);
	assert.equal(agent.results.length, 1);
});

test('asks for the fixed series and each disk it can name', () => {
	const status = { disks: [{ mount: '/' }, { mount: 'bad\nmount' }, { mount: 'x'.repeat(256) }, { mount: '' }] };
	assert.deepEqual(wantedSeries(status).slice(5), ['disks.read_bytes_per_s:/', 'disks.write_bytes_per_s:/']);
	assert.equal(wantedSeries({ disks: null }).length, 5);
});

test('asks at most 16 series at a time, with the mount encoded', () => {
	const ids = Array.from({ length: 20 }, (_, i) => `disks.used_bytes:/m${i}&x=#`);
	const urls = historyUrls('24h', ids);
	assert.equal(urls.length, 2);
	const asked = urls.flatMap((url) => new URL(url, 'http://a').searchParams.getAll('series'));
	assert.deepEqual(asked, ids);
	assert.equal(new URL(urls[0], 'http://a').searchParams.getAll('series').length, MAX_SERIES);
});

test('asks the history of a period only when it can have changed', async () => {
	const source = new FakeHistorySource();
	let at = 0;
	const history = createHistory({ fetchJson: source.fetchJson, now: () => at });
	const ids = wantedSeries({ disks: [] });
	const first = history.refresh('1h', ids);
	assert.equal(history.refresh('1h', ids), null);
	await first;
	assert.equal(history.get('1h').series.size, 5);
	at = 59000;
	assert.equal(history.refresh('1h', ids), null);
	at = 60000;
	await history.refresh('1h', ids);
	await history.refresh('1h', ids.concat('disks.used_bytes:/'));
	await history.refresh('10min', ids);
	assert.equal(source.asked.length, 4);
	history.expire();
	await history.refresh('10min', ids);
	assert.equal(source.asked.length, 5);
});

test('keeps what it had when a request fails, and tells a missing history apart', async () => {
	const source = new FakeHistorySource();
	let at = 0;
	const history = createHistory({ fetchJson: source.fetchJson, now: () => at });
	await history.refresh('1h', ['cpu.usage_pct']);
	source.failWith = 500;
	at = 60000;
	await history.refresh('1h', ['cpu.usage_pct']);
	assert.equal(history.get('1h').state, 'failed');
	assert.equal(history.get('1h').series.size, 1);
	source.failWith = 503;
	at = 70000;
	await history.refresh('1h', ['cpu.usage_pct']);
	await settled();
	assert.equal(history.get('1h').state, 'unavailable');
});

test('a period that loads leaves the one before on the page', () => {
	const hold = createHold();
	const [loading, hour, week] = [{ state: 'loading' }, { state: 'ok' }, { state: 'loading' }];
	assert.equal(hold('1h', loading).entry, loading);
	assert.equal(hold('1h', hour).entry, hour);
	assert.deepEqual(hold('7d', week), { period: '1h', entry: hour });
	week.state = 'failed';
	assert.deepEqual(hold('7d', week), { period: '7d', entry: week });
});
