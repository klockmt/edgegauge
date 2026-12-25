import assert from 'node:assert/strict';
import test from 'node:test';
import { isNumber } from '../format.js';
import { sayIn } from './fakes.js';

const en = sayIn('en').format;
const pt = sayIn('pt-BR').format;

test('only finite numbers are numbers', () => {
	assert.ok(isNumber(0));
	for (const value of [null, undefined, NaN, Infinity, '1']) assert.ok(!isNumber(value), String(value));
});

test('reads "no data", never 0, for anything that is not a number', () => {
	for (const name of ['percent', 'size', 'duration', 'load', 'share', 'temperature', 'frequency', 'byteRate', 'bitRate']) {
		assert.equal(en[name](null), 'no data', name);
		assert.equal(pt[name](undefined), 'sem dados', name);
	}
	assert.equal(en.value(null, 'w'), 'no data');
});

test('keeps the same decimals for the same quantity', () => {
	assert.deepEqual([en.percent(96), en.percent(7.9)], ['96%', '8%']);
	assert.deepEqual([en.share(3), en.share(74.3)], ['3.0%', '74.3%']);
	assert.deepEqual([en.load(1), pt.load(9.12)], ['1.00', '9,12']);
	assert.deepEqual([en.byteRate(400000), en.byteRate(0)], ['400.0 kB/s', '0.0 kB/s']);
	assert.equal(pt.bitRate(775000), '6,2 Mbit/s');
});

test('sizes in binary steps', () => {
	assert.equal(en.size(512), '512 B');
	assert.equal(en.size(100663296), '96 MB');
	assert.equal(pt.size(102005473280), '95,0 GB');
	assert.equal(en.size(2 * 1024 ** 4), '2.0 TB');
});

test('durations in the largest useful units', () => {
	assert.equal(en.duration(0), '0 s');
	assert.equal(en.duration(340), '5 min');
	assert.equal(en.duration(3600), '1 h');
	assert.equal(en.duration(5400), '1 h 30 min');
	assert.equal(en.duration(1096860), '12 days');
	assert.equal(pt.duration(172800), '2 dias');
	assert.equal(en.duration(-3), '0 s');
});

test('each unit of the API, and one it does not know', () => {
	const shown = {
		count: [212, '212'],
		pct: [78, '78%'],
		bytes: [1024, '1 KB'],
		bytes_per_s: [1500000, '1.5 MB/s'],
		s: [0, '0 s'],
		ms: [12.4, '12 ms'],
		c: [33, '33 °C'],
		mhz: [1209, '1,209 MHz'],
		v: [4.12, '4.12 V'],
		a: [0.5, '0.50 A'],
		w: [2.9, '2.9 W'],
		wh: [41.6, '41.6 Wh'],
		lux: [3.14159, '3.14 lux'],
		constructor: [1, '1.00 constructor'],
	};
	for (const [unit, [value, text]] of Object.entries(shown)) assert.equal(en.value(value, unit), text, unit);
	assert.equal(en.value(7, null), '7.00');
});
