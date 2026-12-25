import assert from 'node:assert/strict';
import test from 'node:test';
import { createMotion, pointColumns, shiftOf } from '../motion.js';

class FakeLit {
	played = [];

	getAttribute() {
		return '82';
	}

	animate(frames, options) {
		this.played.push({ frames, options });
	}
}

class FakeRoot {
	lit = new FakeLit();

	querySelectorAll() {
		return [this.lit];
	}
}

const entry = (mean, state = 'ok') => ({ state, series: new Map([['cpu', { id: 'cpu', mean }]]) });

const CHARTS = new Map([['sec-cpu', {}]]);

class FakeZoom {
	started = 0;

	start() {
		this.started += 1;
	}
}

function moving(reduced = false, zoom = null) {
	const root = new FakeRoot();
	return { motion: createMotion({ root, reduced: () => reduced, zoom }), played: root.lit.played };
}

test('finds how far the history moved, whatever its last point became', () => {
	assert.equal(shiftOf([1, 2, 3, 4], [2, 3, 4, 5]), 1);
	assert.equal(shiftOf([1, 2, 3, 4], [2, 3, 9, 5]), 1);
	assert.equal(shiftOf([1, 2, 3, 4, 5], [3, 4, 5, 6, 7]), 2);
	assert.equal(shiftOf([1, 2, 3, 4], [1, 2, 3, 8]), 0);
	assert.equal(shiftOf([5, 1, 7, 2, 9, 4], [8, 8, 8, 8, 8, 8]), 0);
	assert.equal(shiftOf([], []), 0);
	assert.equal(shiftOf([1, 2], [1, 2, 3]), 0);
});

test('a point is as wide as the panel gives it', () => {
	assert.equal(pointColumns(91, 91), 1);
	assert.equal(pointColumns(181, 91), 2);
});

test('a new period sweeps once, when its history is there', () => {
	const { motion, played } = moving();
	const held = entry([1, 2, 3, 4]);
	motion.drawn('1h', entry([], 'loading'), CHARTS);
	assert.equal(played.length, 0);
	motion.drawn('1h', held, CHARTS);
	motion.drawn('1h', held, CHARTS);
	assert.equal(played.length, 1);
	assert.match(played[0].frames[0].clipPath, /^inset/);
	assert.ok(played[0].options.delay > 0, 'the first one waits for the page to appear');
	motion.drawn('7d', entry([4, 3, 2, 1]), CHARTS);
	assert.equal(played.length, 2);
	assert.equal(played[1].options.delay, 0);
});

test('a new point pushes the line by its width, and the same history does not move', () => {
	const { motion, played } = moving();
	motion.drawn('1h', entry([1, 2, 3, 4]), CHARTS);
	motion.drawn('1h', entry([2, 3, 4, 5]), CHARTS);
	assert.equal(played.at(-1).frames[0].transform, 'translateX(27px)');
	motion.drawn('1h', entry([2, 3, 4, 5]), CHARTS);
	assert.equal(played.length, 2);
});

test('with less motion asked for nothing moves', () => {
	const { motion, played } = moving(true);
	motion.drawn('1h', entry([1, 2, 3, 4]), CHARTS);
	motion.drawn('1h', entry([2, 3, 4, 5]), CHARTS);
	assert.equal(played.length, 0);
});

test('a browser that refuses a frame does not stop the page', () => {
	const { motion } = moving();
	const pixelless = { animate: () => { throw new TypeError('unknown frame'); } };
	assert.doesNotThrow(() => motion.animate(pixelless, [], {}));
	assert.doesNotThrow(() => motion.pulse(null));
});

test('from one period to another the charts are zoomed, the first time they light up', () => {
	const zoom = new FakeZoom();
	const { motion, played } = moving(false, zoom);
	motion.drawn('1h', entry([1, 2, 3, 4]), CHARTS);
	assert.deepEqual([zoom.started, played.length], [0, 1]);
	motion.drawn('7d', entry([4, 3, 2, 1]), CHARTS);
	assert.equal(zoom.started, 1);
	const still = moving(true, zoom).motion;
	still.drawn('1h', entry([1, 2, 3, 4]), CHARTS);
	still.drawn('7d', entry([4, 3, 2, 1]), CHARTS);
	assert.equal(zoom.started, 1);
});
