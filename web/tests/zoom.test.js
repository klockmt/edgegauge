import assert from 'node:assert/strict';
import test from 'node:test';
import { lampsPath, litBy } from '../chart.js';
import { createZoom, lampsBetween, spanOf, windowOf } from '../zoom.js';

const chart = (step, mean) => ({
	step,
	top: 100,
	columns: mean.length,
	lines: [{ at: 0, data: { mean } }],
	sinceText: (seconds) => `${Math.round(seconds)} s ago`,
});
const rising = Array.from({ length: 30 }, (_, i) => i * 3);
const HOUR = chart(60, rising);
const DAY = chart(1440, rising.toReversed());

class FakeStyle {
	d = null;

	setProperty(name, value) {
		this[name] = value;
	}

	removeProperty(name) {
		this[name] = null;
	}
}

/** One section with one line, and the frames the zoom asked for. */
class FakePanel {
	path = { style: new FakeStyle() };
	since = { textContent: '' };
	frames = [];
	top = 0;
	zoom = createZoom({ root: this, nextFrame: (run) => this.frames.push(run), screenHeight: () => 800 });

	getBoundingClientRect() {
		return { top: this.top, bottom: this.top + 200 };
	}

	querySelector(selector) {
		return { '.line-0': this.path, '.since': this.since }[selector] ?? this;
	}

	frame(ms) {
		this.frames.splice(0).forEach((run) => run(ms));
	}
}

const between = (from, to) => [new Map([['sec-cpu', from]]), new Map([['sec-cpu', to]])];

test('a window takes the finer history first, then the coarser, then nothing', () => {
	const [fine, coarse] = [{ step: 1, values: [8, 9] }, { step: 2, values: [1, 2, 3] }];
	assert.deepEqual(windowOf(fine, coarse, 4, 5), [1, 2, 2, 8, 9]);
	assert.deepEqual(windowOf(fine, coarse, 8, 3), [null, 1, 9]);
	assert.deepEqual(windowOf({ step: 1, values: [null, 9] }, coarse, 1, 2), [null, 9]);
});

test('starts at the period left and ends at the one chosen, in both directions', () => {
	const drawn = ({ columns, top, lines }) => lampsPath(litBy({}, lines[0], top, columns));
	const rows = (path) => path.split('M').slice(1).map((lamp) => lamp.split(/[ .]/)).map(([x, , y]) => [Number(x), Number(y)]);
	const near = (a, b) => rows(a).every(([x, y]) => rows(b).some(([u, v]) => Math.abs(x - u) <= 1 && Math.abs(y - v) <= 1));
	for (const [from, to] of [[HOUR, DAY], [DAY, HOUR]]) {
		assert.ok(near(lampsBetween(from, to, 0, spanOf(HOUR)), drawn(HOUR)));
	}
	assert.ok(!near(lampsBetween(HOUR, DAY, 0, spanOf(DAY)), drawn(HOUR)));
});

test('the time grows on the way and the page gets its own drawing back', () => {
	const panel = new FakePanel();
	panel.zoom.start(...between(HOUR, DAY));
	assert.match(panel.path.style.d, /^path\("M/);
	const seen = [0, 400, 800, 1200].map((ms) => {
		panel.frame(ms);
		return parseInt(panel.since.textContent, 10);
	});
	assert.deepEqual(seen, seen.toSorted((a, b) => a - b));
	panel.frame(1600);
	assert.equal(panel.path.style.d, null);
	assert.equal(panel.since.textContent, `${1440 * 30} s ago`);
	assert.equal(panel.frames.length, 0);
});

test('a period chosen on the way goes on from where the zoom was', () => {
	const panel = new FakePanel();
	panel.zoom.start(...between(HOUR, DAY));
	panel.frame(0);
	panel.frame(750);
	const { span } = panel.zoom.running;
	panel.zoom.start(...between(DAY, HOUR));
	assert.equal(panel.zoom.running.span, span);
	panel.frame(800);
	assert.equal(panel.frames.length, 1, 'the zoom left behind asks for no more frames');
});

test('a chart out of the screen is not drawn on the way', () => {
	const panel = new FakePanel();
	panel.top = 900;
	panel.zoom.start(...between(HOUR, DAY));
	assert.equal(panel.path.style.d, null);
	assert.equal(panel.frames.length, 0);
});
