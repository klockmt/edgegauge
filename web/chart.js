// The geometry of a chart, in a 1000 by 100 box that the page stretches. A null is a gap.
import { isNumber } from './format.js';

const WIDTH = 1000;

const x = (i, count) => ((i / Math.max(1, count - 1)) * WIDTH).toFixed(1);
// One unit of margin above and below keeps the stroke inside the box.
const y = (value, top) => (99 - Math.min(Math.max(value / top, 0), 1) * 98).toFixed(2);

/**
 * The runs of indices that have every column, so that a gap breaks the line.
 * @example runs([1, null, 3, 4]) // [[0], [2, 3]]
 */
export function runs(...columns) {
	const found = [];
	let open = null;
	columns[0].forEach((_, i) => {
		if (!columns.every((column) => isNumber(column[i]))) {
			open = null;
			return;
		}
		if (!open) found.push((open = []));
		open.push(i);
	});
	return found;
}

/** A single point gets a short stroke, which the round line cap draws as a dot. */
export function linePath(values, top) {
	const point = (i) => `${x(i, values.length)} ${y(values[i], top)}`;
	const stroke = (run) => (run.length === 1 ? `M${point(run[0])}h0.5` : `M${run.map(point).join('L')}`);
	return runs(values).map(stroke).join('');
}

/** The area between the lowest and the highest value of each point. */
export function bandPath(low, high, top) {
	const edge = (values, run) => run.map((i) => `${x(i, values.length)} ${y(values[i], top)}`);
	const area = (run) => `M${[...edge(high, run), ...edge(low, run).reverse()].join('L')}Z`;
	return runs(low, high)
		.filter((run) => run.length > 1)
		.map(area)
		.join('');
}

/**
 * The lowest and the highest value recorded, peaks included, or null with nothing recorded.
 * @example extent({ mean: [2], min: [1], max: [9] }) // { low: 1, high: 9 }
 */
export function extent({ mean, min, max }) {
	const lows = (min.some(isNumber) ? min : mean).filter(isNumber);
	const highs = (max.some(isNumber) ? max : mean).filter(isNumber);
	if (!lows.length || !highs.length) return null;
	return { low: lows.reduce((a, b) => Math.min(a, b)), high: highs.reduce((a, b) => Math.max(a, b)) };
}

/**
 * The next round number (1, 2 or 5 times a power of ten) that holds the value.
 * @example niceTop(7.2) // 10
 */
export function niceTop(value) {
	if (!isNumber(value) || value <= 0) return 1;
	const power = 10 ** Math.floor(Math.log10(value));
	const step = [1, 2, 5, 10].find((factor) => value <= factor * power) ?? 10;
	return step * power;
}

/** The first point that has a value, or -1: what comes before it was not recorded. */
export const firstRecorded = (values) => values.findIndex(isNumber);
