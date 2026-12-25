import assert from 'node:assert/strict';
import test from 'node:test';
import { bandPath, extent, firstRecorded, linePath, niceTop, runs } from '../chart.js';

test('a null breaks the line, never a zero', () => {
	assert.deepEqual(runs([1, null, 3, 4]), [[0], [2, 3]]);
	assert.deepEqual(runs([1, 2], [1, null]), [[0]]);
	assert.equal(linePath([0, 100, null, 50, 50], 100), 'M0.0 99.00L250.0 1.00M750.0 50.00L1000.0 50.00');
	assert.equal(linePath([null, null], 100), '');
});

test('a single point between gaps is still drawn', () => {
	assert.equal(linePath([null, 50, null], 100), 'M500.0 50.00h0.5');
});

test('values beyond the scale stay inside the box', () => {
	assert.equal(linePath([-5, 200], 100), 'M0.0 99.00L1000.0 1.00');
});

test('the band runs along the highest values and back along the lowest', () => {
	assert.equal(bandPath([0, 0], [100, 50], 100), 'M0.0 1.00L1000.0 50.00L1000.0 99.00L0.0 99.00Z');
	assert.equal(bandPath([null, 0, null], [null, 1, null], 100), '');
});

test('the range keeps the peaks a mean would hide', () => {
	assert.deepEqual(extent({ mean: [2, 3], min: [1, null], max: [9, 4] }), { low: 1, high: 9 });
	assert.deepEqual(extent({ mean: [2], min: [null], max: [null] }), { low: 2, high: 2 });
	assert.equal(extent({ mean: [null], min: [null], max: [null] }), null);
});

test('a round top for a scale without a fixed one', () => {
	assert.deepEqual([0.3, 1, 7.2, 27.1, 100, 101].map(niceTop), [0.5, 1, 10, 50, 100, 200]);
	assert.equal(niceTop(0), 1);
	assert.equal(niceTop(null), 1);
});

test('finds where recording began', () => {
	assert.equal(firstRecorded([null, null, 0]), 2);
	assert.equal(firstRecorded([null]), -1);
});
