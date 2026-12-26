import assert from 'node:assert/strict';
import test from 'node:test';
import { keepingFocus } from '../dom.js';
import { pageTitle } from '../model.js';
import { createSession } from '../session.js';
import { FakeDocument, FakeTimers, fixture, settled } from './fakes.js';

class FakeHistory {
	asked = [];
	expired = 0;

	refresh(period, ids) {
		this.asked.push({ period, ids });
		return Promise.resolve();
	}

	expire() {
		this.expired += 1;
	}
}

/** A page with an agent that answers at once, or refuses while `down`. */
class FakePage {
	timers = new FakeTimers();
	history = new FakeHistory();
	drawn = [];
	requests = 0;
	down = false;
	ageS = 0;
	seen = true;

	session = createSession({
		request: async () => {
			this.requests += 1;
			if (this.down) throw new Error('refused');
			return { status: fixture('status-ok'), ageS: this.ageS };
		},
		history: this.history,
		periods: ['10min', '1h', '24h'],
		draw: (state) => this.drawn.push({ ...state }),
		hidden: () => !this.seen,
		now: () => ({ mono: this.timers.at, wall: this.timers.at }),
		timers: this.timers,
	});

	async open(ms = 0) {
		this.session.watch();
		await this.timers.pass(ms);
	}
}

test('draws before the first answer, then asks the history of the disks it was told of', async () => {
	const page = new FakePage();
	await page.open();
	assert.equal(page.drawn[0].status, null);
	assert.equal(page.session.state.status.machine.name, 'moto-g60');
	assert.equal(page.history.asked[0].period, '1h');
	assert.ok(page.history.asked[0].ids.includes('disks.read_bytes_per_s:/'));
});

test('once the first history is there the other periods are asked for, one time only', async () => {
	const page = new FakePage();
	await page.open(5000);
	const asked = page.history.asked.map((a) => a.period);
	assert.equal(asked[0], '1h');
	for (const other of ['10min', '24h']) assert.equal(asked.filter((period) => period === other).length, 1, other);
});

test('a silent agent keeps the last answer and is not asked for history', async () => {
	const page = new FakePage();
	await page.open(1000);
	page.down = true;
	await page.timers.pass(1000);
	const before = page.history.asked.length;
	await page.timers.pass(5000);
	assert.ok(page.session.state.failed && page.session.state.status);
	assert.equal(page.history.asked.length, before);
	assert.equal(page.history.expired, 0);
	page.down = false;
	await page.timers.pass(1000);
	assert.equal(page.history.expired, 1);
	assert.ok(!page.session.state.failed);
});

test('hidden, it asks nothing; seen again, it draws and asks at once', async () => {
	const page = new FakePage();
	await page.open(2000);
	page.seen = false;
	page.session.watch();
	const [requests, drawn, asked] = [page.requests, page.drawn.length, page.history.asked.length];
	await page.timers.pass(60000);
	page.session.choose('24h');
	assert.deepEqual([page.requests, page.drawn.length, page.history.asked.length], [requests, drawn + 1, asked]);
	page.seen = true;
	page.session.watch();
	await settled();
	assert.equal(page.requests, requests + 1);
	assert.equal(page.history.asked.at(-1).period, '24h');
});

test('redraws every second for the age, even with no answer', async () => {
	const page = new FakePage();
	page.down = true;
	await page.open(3000);
	assert.equal(page.session.state.status, null);
	assert.ok(page.drawn.length >= 6);
});

test('the tab is named after the machine', () => {
	assert.equal(pageTitle(fixture('status-ok')), 'moto-g60, edgegauge');
	assert.equal(pageTitle(fixture('status-nulls')), 'edgegauge');
	assert.equal(pageTitle(null), 'edgegauge');
});

test('moving an element keeps the focus it holds, and takes none it did not', () => {
	const document = new FakeDocument();
	const box = document.createElement('fieldset');
	const input = box.insertBefore(document.createElement('input'), null);
	document.activeElement = input;
	keepingFocus(box, () => document.body.insertBefore(box, null));
	assert.deepEqual(input.calls, ['focus']);
	document.activeElement = document.body;
	keepingFocus(box, () => {});
	assert.deepEqual(input.calls, ['focus']);
});

test('a hub answers for a silent machine: the figures are old, and the history is asked all the same', async () => {
	const page = new FakePage();
	page.ageS = 90;
	await page.open();
	const { failed, answeredAt } = page.session.state;
	assert.equal(failed, true);
	assert.equal(page.timers.at - answeredAt.mono, 90000);
	assert.ok(page.history.asked.length > 0);
	assert.equal(page.history.expired, 0);
});
