// The way from one period to another: the time a chart spans grows or shrinks, held at "now".
import { lampsPath, litBy } from './chart.js';

const DURATION_MS = 1500;
// Points read for each column, so that a peak of the longer period is not stepped over.
const FINENESS = 4;

const mixed = (from, to, share) => from * (to / from) ** share;
const eased = (t) => t * t * (3 - 2 * t);

/** The seconds a chart's history spans. */
export const spanOf = ({ step, lines }) => step * (lines[0].data.mean.length - 1);

// The axis counts whole points: 60 of a minute are an hour, though the last is 59 minutes after the first.
const sinceAt = (chart, span) => chart.sinceText((span / spanOf(chart)) * chart.step * chart.lines[0].data.mean.length);

function valueAgo(values, step, ago) {
	const at = Math.round(values.length - 1 - ago / step);
	return at < 0 ? undefined : values[at];
}

/**
 * The last `span` seconds as so many values: from the finer history as far back as it goes, and
 * from the coarser one before that. Each is `{ step, values }`.
 * @example windowOf({ step: 1, values: [8, 9] }, { step: 2, values: [1, 2, 3] }, 4, 5) // [1, 2, 2, 8, 9]
 */
export function windowOf(fine, coarse, span, count) {
	return Array.from({ length: count }, (_, i) => {
		const ago = span * (1 - i / (count - 1));
		const near = valueAgo(fine.values, fine.step, ago);
		return (near === undefined ? valueAgo(coarse.values, coarse.step, ago) : near) ?? null;
	});
}

const historyOf = (chart, at) => ({ step: chart.step, values: chart.lines.find((l) => l.at === at)?.data.mean ?? [] });

/** The lamps of one line of `to` when its panel spans so many seconds on the way from `from`. */
export function lampsBetween(from, to, at, span) {
	const [fine, coarse] = [from, to].sort((a, b) => a.step - b.step).map((chart) => historyOf(chart, at));
	const mean = windowOf(fine, coarse, span, to.columns * FINENESS);
	return lampsPath(litBy(to, { at, data: { mean } }, to.top, to.columns));
}

class Zoom {
	running = null;

	constructor({ root, nextFrame, screenHeight }) {
		Object.assign(this, { root, nextFrame, screenHeight });
	}

	/** Goes from the charts drawn before to the ones on the page now, both by their section's id. */
	start(before, after) {
		const from = this.running?.span ?? null;
		this.finish();
		const moves = [...after].filter(([id]) => before.has(id)).map(([id, to]) => this.moveOf(id, before.get(id), to)).filter(Boolean);
		if (!moves.length) return;
		const run = { span: from ?? spanOf(before.values().next().value), moves, startedAt: null };
		run.from = run.span;
		this.running = run;
		this.draw(run, 0);
		this.nextFrame((at) => this.step(run, at));
	}

	moveOf(id, from, to) {
		const section = this.root.querySelector(`[id="${id}"]`);
		const { top, bottom } = section.getBoundingClientRect();
		// A phone shows two or three charts at a time: drawing the others would only cost frames.
		if (bottom < 0 || top > this.screenHeight()) return null;
		const paths = to.lines.map(({ at }) => ({ at, path: section.querySelector(`.line-${at}`) }));
		return { from, to, paths, since: section.querySelector('.since') };
	}

	step(run, at) {
		if (this.running !== run) return;
		run.startedAt ??= at;
		const t = (at - run.startedAt) / DURATION_MS;
		if (t >= 1) return this.finish();
		this.draw(run, eased(Math.max(0, t)));
		this.nextFrame((next) => this.step(run, next));
	}

	// The style goes over the attribute, which the page keeps up to date underneath.
	draw(run, share) {
		run.span = mixed(run.from, spanOf(run.moves[0].to), share);
		run.moves.forEach(({ from, to, paths, since }) => {
			paths.forEach(({ at, path }) => path.style.setProperty('d', `path("${lampsBetween(from, to, at, run.span)}")`));
			if (since) since.textContent = sinceAt(to, run.span);
		});
	}

	finish() {
		this.running?.moves.forEach(({ to, paths, since }) => {
			paths.forEach(({ path }) => path.style.removeProperty('d'));
			if (since) since.textContent = sinceAt(to, spanOf(to));
		});
		this.running = null;
	}
}

/**
 * `root` holds the charts, `nextFrame(run)` calls `run(ms)` before the next drawing of the screen, and
 * `screenHeight()` is in px.
 * @example createZoom({ root: main, nextFrame, screenHeight }).start(hourCharts, dayCharts)
 */
export const createZoom = (ports) => new Zoom(ports);
