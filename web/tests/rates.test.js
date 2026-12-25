import assert from 'node:assert/strict';
import test from 'node:test';
import { createRates, HOLD_MS, rateUnit } from '../rates.js';
import { sayIn } from './fakes.js';

test('a quiet machine reads in kilo, not as zero', () => {
	const { format } = sayIn('pt-BR');
	assert.equal(format.bitRate(1250), '10,0 kbit/s');
	assert.equal(format.byteRate(12032), '12,0 kB/s');
	assert.equal(format.byteRate(0), '0,0 kB/s');
});

test('the unit follows the size, up to giga', () => {
	const { format } = sayIn('en');
	assert.equal(format.bitRate(125_000), '1.0 Mbit/s');
	assert.equal(format.bitRate(250_000_000), '2.0 Gbit/s');
	assert.equal(format.byteRate(3_500_000_000), '3.5 GB/s');
	assert.equal(format.byteRate(5e12), '5,000.0 GB/s');
});

test('a figure around a boundary keeps its unit', () => {
	const { format } = sayIn('en', () => 0);
	const read = (bytes) => format.byteRate(bytes, 'read /');
	const shown = [990_000, 1_010_000, 990_000, 400_000, 100_000].map(read);
	assert.deepEqual(shown, ['990.0 kB/s', '1.0 MB/s', '1.0 MB/s', '0.4 MB/s', '0.1 MB/s']);
});

test('each figure remembers its own unit, and one without a name none', () => {
	const rate = createRates((value, digits) => value.toFixed(digits), () => 0);
	assert.equal(rate(2_000_000, 'B/s', 'a'), '2.0 MB/s');
	assert.equal(rate(500_000, 'B/s', 'b'), '500.0 kB/s');
	assert.equal(rate(500_000, 'B/s', 'a'), '0.5 MB/s');
	assert.equal(rate(2_000_000, 'B/s'), '2.0 MB/s');
	assert.equal(rate(500_000, 'B/s'), '500.0 kB/s');
});

test('a smaller unit comes after staying small, however often the figure is drawn', () => {
	let held = rateUnit(5e9, undefined, 0);
	assert.equal(held.step, 2);
	for (let draw = 0; draw < 20; draw += 1) held = rateUnit(10, held, 100);
	assert.equal(held.step, 2);
	assert.equal(rateUnit(10, held, 100 + HOLD_MS - 1).step, 2);
	assert.equal(rateUnit(10, held, 100 + HOLD_MS).step, 0);
});

test('traffic in between starts the wait again', () => {
	let held = rateUnit(2e6, undefined, 0);
	held = rateUnit(10, held, 1000);
	held = rateUnit(3e6, held, 5000);
	assert.equal(rateUnit(10, held, 8000).step, 1);
});

test('bursts a second apart do not change the unit each time', () => {
	const clock = { at: 0 };
	const { format } = sayIn('en', () => clock.at);
	const read = (bytes) => {
		clock.at += 1000;
		return format.byteRate(bytes, 'read /');
	};
	const shown = [20_000_000, 0, 30_000_000, 4_000, 40_000, 25_000_000].map(read);
	assert.deepEqual(shown, ['20.0 MB/s', '0.0 MB/s', '30.0 MB/s', '0.00 MB/s', '0.04 MB/s', '25.0 MB/s']);
});
