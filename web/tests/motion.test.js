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

function moving(reduced = false) {
	const root = new FakeRoot();
	return { motion: createMotion({ root, reduced: () => reduced }), played: root.lit.played };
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
	motion.drawn('1h', entry([], 'loading'));
	assert.equal(played.length, 0);
	motion.drawn('1h', held);
	motion.drawn('1h', held);
	assert.equal(played.length, 1);
	assert.match(played[0].frames[0].clipPath, /^inset/);
	assert.ok(played[0].options.delay > 0, 'the first one waits for the page to appear');
	motion.drawn('7d', entry([4, 3, 2, 1]));
	assert.equal(played.length, 2);
	assert.equal(played[1].options.delay, 0);
});

test('a new point pushes the line by its width, and the same history does not move', () => {
	const { motion, played } = moving();
	motion.drawn('1h', entry([1, 2, 3, 4]));
	motion.drawn('1h', entry([2, 3, 4, 5]));
	assert.equal(played.at(-1).frames[0].transform, 'translateX(27px)');
	motion.drawn('1h', entry([2, 3, 4, 5]));
	assert.equal(played.length, 2);
});

test('with less motion asked for nothing moves', () => {
	const { motion, played } = moving(true);
	motion.drawn('1h', entry([1, 2, 3, 4]));
	motion.drawn('1h', entry([2, 3, 4, 5]));
	assert.equal(played.length, 0);
});

test('a browser that refuses a frame does not stop the page', () => {
	const { motion } = moving();
	const pixelless = { animate: () => { throw new TypeError('unknown frame'); } };
	assert.doesNotThrow(() => motion.animate(pixelless, [], {}));
	assert.doesNotThrow(() => motion.pulse(null));
});
