import assert from 'node:assert/strict';
import test from 'node:test';
import { createRates, rateStep } from '../rates.js';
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
	const { format } = sayIn('en');
	const read = (bytes) => format.byteRate(bytes, 'read /');
	const shown = [990_000, 1_010_000, 990_000, 400_000, 100_000, 99_000].map(read);
	assert.deepEqual(shown, ['990.0 kB/s', '1.0 MB/s', '1.0 MB/s', '0.4 MB/s', '0.1 MB/s', '99.0 kB/s']);
});

test('each figure remembers its own unit, and one without a name none', () => {
	const rate = createRates((value, digits) => value.toFixed(digits));
	assert.equal(rate(2_000_000, 'B/s', 'a'), '2.0 MB/s');
	assert.equal(rate(500_000, 'B/s', 'b'), '500.0 kB/s');
	assert.equal(rate(500_000, 'B/s', 'a'), '0.5 MB/s');
	assert.equal(rate(2_000_000, 'B/s'), '2.0 MB/s');
	assert.equal(rate(500_000, 'B/s'), '500.0 kB/s');
});

test('the step jumps over more than one unit at once', () => {
	assert.equal(rateStep(5e9, 0), 2);
	assert.equal(rateStep(10, 2), 0);
});
