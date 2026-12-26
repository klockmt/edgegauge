import assert from 'node:assert/strict';
import test from 'node:test';
import { fetchStatus } from '../agent.js';
import { createFormat } from '../format.js';
import { apiOf, machinesView, readMachines } from '../machines.js';
import { createWords } from '../words.js';
import { fixture } from './fakes.js';

const words = createWords('en');
const say = { words, format: createFormat(words) };
const server = { id: null, name: 'server', kind: 'server', state: 'ok', age_s: 0 };
const phone = { id: 'moto-g60', name: 'moto-g60', kind: 'phone', state: 'attention', age_s: 4 };

const textOf = (node) => (typeof node === 'string' ? node : node.children.map(textOf).join(' '));
const linksOf = (machines, chosen) => machinesView(machines, chosen, say)[1].children.map((row) => row.children[0]);

test('asks the hub for the machine that is chosen, and the agent itself for its own', () => {
	assert.equal(apiOf('')('api/v1/history?period=1h'), 'api/v1/history?period=1h');
	assert.equal(apiOf('?machine=moto-g60')('api/v1/history?period=1h'), 'api/v1/machines/moto-g60/history?period=1h');
	assert.equal(apiOf('?machine=../x')('api/v1/status'), 'api/v1/machines/..%2Fx/status');
});

test('there is nothing to open for one machine alone', () => {
	assert.deepEqual(machinesView([server], null, say), []);
});

test('links every machine, marks the chosen one and says how each is', () => {
	const links = linksOf([server, phone], 'moto-g60');
	assert.deepEqual(
		links.map((a) => [a.attrs.href, a.attrs['aria-current'], a.attrs.class]),
		[
			['./', null, 'live'],
			['?machine=moto-g60', 'page', 'live'],
		],
	);
	assert.match(textOf(links[0]), /server All is well/);
});

test('a machine with a problem still answers: the sign is beside the word, not on the pixel', () => {
	const [, link] = linksOf([server, { ...phone, state: 'problem' }], null);
	assert.equal(link.attrs.class, 'live');
	const tag = link.children.at(-1).children[0];
	assert.equal(tag.attrs.class, 'tag problem');
	assert.match(tag.children[0].attrs.class, /icon-problem/);
	assert.match(textOf(link), /moto-g60 .*Problem/);
});

test('a machine that is silent is never said to be well', () => {
	const [gone, never] = linksOf([{ ...server, age_s: 90 }, { ...phone, state: null, age_s: null }], null);
	assert.equal(gone.attrs.class, 'lost');
	assert.match(textOf(gone), /No answer for/);
	assert.equal(never.attrs.class, 'lost');
	assert.match(textOf(never), /No answer yet/);
});

test('refuses a list in another format', () => {
	assert.throws(() => readMachines({ schema: 'other' }), /expected edgegauge.machines/);
});

test('reads the age of the figures a hub kept', async () => {
	const answer = (headers) => async () => new Response(JSON.stringify(fixture('status-ok')), { headers });
	assert.equal((await fetchStatus('x', null, answer({ age: '75' }))).ageS, 75);
	assert.equal((await fetchStatus('x', null, answer({}))).ageS, 0);
});
