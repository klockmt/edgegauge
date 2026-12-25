import assert from 'node:assert/strict';
import test from 'node:test';
import { modelOf } from '../model.js';
import { branches, createPartitions } from '../partitions.js';
import { shownDisks } from '../series.js';
import { detailView } from '../view.js';
import { byId, fixture, sayIn, textOf } from './fakes.js';

const answer = fixture('block-devices');

class FakeAgent {
	asked = 0;
	down = false;
	at = 0;
	partitions = createPartitions({ fetchJson: (url) => this.answer(url), now: () => this.at });

	async answer(url) {
		this.asked += 1;
		assert.equal(url, 'api/v1/block-devices');
		if (this.down) throw new Error('refused');
		return answer;
	}
}

const device = (name, ...children) => ({ name, children });

test('draws the lines that lsblk draws', () => {
	const tree = [device('a', device('a1', device('m')), device('a2', device('n'))), device('b')];
	const lines = branches(tree).map((d) => d.lead + d.name);
	assert.deepEqual(lines, ['a', '├─a1', '│ └─m', '└─a2', '  └─n', 'b']);
});

test('asks again after a minute, and sooner after a failure, keeping what it had', async () => {
	const agent = new FakeAgent();
	const first = agent.partitions.refresh();
	assert.equal(agent.partitions.refresh(), null, 'one question at a time');
	await first;
	assert.equal(agent.partitions.held.devices, answer.devices);
	agent.at = 59999;
	assert.equal(agent.partitions.refresh(), null);
	agent.at = 60000;
	agent.down = true;
	await agent.partitions.refresh();
	assert.equal(agent.partitions.held.state, 'ok');
	agent.at = 70000;
	await agent.partitions.refresh();
	assert.equal(agent.asked, 3);
});

test('says so when it could not be read at all', async () => {
	const agent = new FakeAgent();
	agent.down = true;
	await agent.partitions.refresh();
	assert.deepEqual(agent.partitions.held, { state: 'failed', devices: null });
});

function page(status, partitions) {
	const state = { status, answeredAt: { mono: 0, wall: 0 }, failed: false, period: '1h' };
	const history = { state: 'loading', series: new Map(), step: 0 };
	return detailView(modelOf(state, sayIn('en'), { mono: 0, wall: 0 }, history, new Map(), partitions));
}

test('the fold lists every device with its size, type and mounts', () => {
	const text = textOf(byId(page(fixture('status-ok'), { state: 'ok', devices: answer.devices }), 'sec-partitions'));
	assert.match(text, /Name Size Type Mounted on/);
	assert.match(text, /└─ root 96\.2 GB crypt \/ 8% \/home \/var\/log/);
	assert.match(text, /zram0 1\.7 GB disk Swap/);
	assert.match(textOf(byId(page(fixture('status-ok')), 'sec-partitions')), /Reading the partitions/);
});

test('only the disk of the system has a block, and any other while it asks for attention', () => {
	const status = fixture('status-ok');
	const [root] = status.disks;
	status.disks = [{ ...root, mount: '/data' }, root, { ...root, mount: '/boot' }];
	const places = () => shownDisks(status).map((d) => d.at);
	assert.deepEqual(places(), [1]);
	status.problems = [{ section: 'disks', subject: '/boot', code: 'disk_used', level: 'problem', value: 97 }];
	assert.deepEqual(places(), [1, 2]);
	assert.ok(byId(page(status), 'sec-disk-2'));
	assert.equal(byId(page(status), 'sec-disk-0'), undefined);
	status.disks = [{ ...root, mount: '/data' }];
	assert.deepEqual(places(), [0]);
	assert.deepEqual(shownDisks({ disks: null }), []);
});
