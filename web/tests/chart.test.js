import assert from 'node:assert/strict';
import test from 'node:test';
import { bandLamps, columnsFor, extent, firstRecorded, GUIDES, guideRow, guidesPath, hanging, lampsPath, lineLamps, niceTop, panelPath, ROWS } from '../chart.js';

const BOTTOM = ROWS - 1;
const columnsLit = (lamps) => [...new Set(lamps.map(([column]) => column))];

test('a null leaves its columns dark, never a zero', () => {
	assert.deepEqual(columnsLit(lineLamps([100, 100, null, null, 100], 100, 5)), [0, 1, 4]);
	assert.deepEqual(columnsLit(lineLamps([1, null, null, null, 1], 1, 11)), [0, 1, 9, 10]);
	assert.deepEqual(lineLamps([null, null], 100, 4), []);
});

test('a single point between gaps is still lit, also with fewer columns than points', () => {
	assert.deepEqual(columnsLit(lineLamps([null, 50, null], 100, 3)), [1]);
	const lonely = Array(100).fill(null);
	lonely[37] = 50;
	assert.equal(lineLamps(lonely, 100, 30).length, 1);
});

test('a peak between two columns is not lost', () => {
	const values = Array(300).fill(0);
	values[151] = 100;
	assert.ok(lineLamps(values, 100, 40).some(([, row]) => row === 0));
});

test('a jump lights the rows between, each lamp once', () => {
	for (const values of [[0, 100], [100, 0]]) {
		const lamps = lineLamps(values, 100, 2);
		assert.deepEqual(lamps.map(([, row]) => row).sort((a, b) => a - b), Array.from({ length: ROWS }, (_, row) => row));
	}
});

test('values beyond the scale stay inside the panel', () => {
	const rows = lineLamps([-5, 200], 100, 2).map(([, row]) => row);
	assert.deepEqual([Math.min(...rows), Math.max(...rows)], [0, BOTTOM]);
});

test('the band lights from the lowest to the highest, and nothing in a gap', () => {
	assert.equal(bandLamps([0, 0], [100, 100], 100, 2).length, 2 * ROWS);
	assert.deepEqual(bandLamps([null, 0], [null, 0], 100, 2), [[1, BOTTOM]]);
});

test('lamps keep their size: a wider panel has more of them', () => {
	assert.equal(columnsFor(360), 88);
	assert.equal(columnsFor(720), 178);
	assert.equal(columnsFor(720, 6), 172);
	assert.equal(columnsFor(undefined), columnsFor(0));
	assert.equal(columnsFor(10), 30);
});

test('hanging lamps start at the top and grow down', () => {
	const lit = lineLamps([0, 100], 100, 2, 4);
	assert.deepEqual(lit, [[0, 3], [1, 0], [1, 1], [1, 2]]);
	assert.deepEqual(hanging(lit, 8), [[0, 4], [1, 7], [1, 6], [1, 5]]);
});

test('each guide is on the row its own value lights', () => {
	assert.deepEqual(GUIDES.map(guideRow), [4, 8, 12, 16]);
	for (const guide of GUIDES) assert.deepEqual(lineLamps([guide], 100, 2)[0], [0, guideRow(guide)]);
	assert.equal(guidesPath(40), 'M.5 4.5H40M.5 8.5H40M.5 12.5H40M.5 16.5H40');
});

test('lamps and panel as paths', () => {
	assert.equal(lampsPath([[0, 17], [1, 0]]), 'M0.5 17.5h.01M1.5 0.5h.01');
	assert.equal(panelPath(40).match(/H40/g).length, ROWS);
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
