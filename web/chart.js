// The geometry of a chart: a panel of round lamps, some of them lit. A null is a gap.
import { isNumber } from './format.js';

// 20 steps from the bottom to the top: on a scale of 100 each row is 5, and every guide falls on one.
export const ROWS = 21;
// Of each half of a mirrored chart; the row between them is its zero.
export const HALF_ROWS = 14;
export const MIRRORED_ROWS = 2 * HALF_ROWS + 1;
const DEFAULT_COLUMNS = 82;
const LAMP_PX = 4;

/** The values a scale of 100 is read by. */
export const GUIDES = [80, 60, 40, 20];
// The columns the labels of the guides take, on every chart so that all start at the same place.
export const GUTTER = 6;

/**
 * How many columns of lamps fit a panel this wide, its margin of one lamp and its labels
 * left out; a usual phone's before it was measured.
 * @example columnsFor(360) // 82
 */
export function columnsFor(widthPx) {
	if (!(widthPx > 0)) return DEFAULT_COLUMNS;
	return Math.min(Math.max(Math.round(widthPx / LAMP_PX) - 2 - GUTTER, 30), 300);
}

// Between two points the straight line, and next to a gap the nearest point.
function valueAt(values, position) {
	const [before, after] = [values[Math.floor(position)], values[Math.ceil(position)]];
	if (!isNumber(before) || !isNumber(after)) return values[Math.round(position)] ?? null;
	return before + (after - before) * (position % 1);
}

// Every point falls in a column, so that no peak is lost where there are more points than columns.
function columnValues(values, columns) {
	const step = (values.length - 1) / (columns - 1);
	return Array.from({ length: columns }, (_, column) => {
		const position = column * step;
		const inside = values.slice(Math.max(0, Math.ceil(position - step / 2)), Math.floor(position + step / 2) + 1);
		return [...inside, valueAt(values, position)].filter(isNumber);
	});
}

// Row 0 is at the top of the panel.
const rowOf = (value, top, rows) => Math.round((1 - Math.min(Math.max(value / top, 0), 1)) * (rows - 1));

const spanOf = (values, top, rows) =>
	values.length ? { from: rowOf(Math.max(...values), top, rows), to: rowOf(Math.min(...values), top, rows) } : null;

const lamps = (span, column) =>
	span ? Array.from({ length: Math.max(0, span.to - span.from + 1) }, (_, i) => [column, span.from + i]) : [];

// A jump lights the rows between, in the later column, so that the line stays whole.
function joined(span, before) {
	if (!span || !before) return span;
	return { from: Math.min(span.from, Math.max(before.to + 1, 0)), to: Math.max(span.to, before.from - 1) };
}

/**
 * The lamps `[column, row]` a line of values lights.
 * @example lineLamps([0, 100], 100, 2) // [[0, 20], [1, 0], [1, 1], … [1, 19]]
 */
export function lineLamps(values, top, columns, rows = ROWS) {
	const spans = columnValues(values, columns).map((held) => spanOf(held, top, rows));
	return spans.flatMap((span, column) => lamps(joined(span, spans[column - 1]), column));
}

/** The lamps between the lowest and the highest value of each column. */
export function bandLamps(low, high, top, columns) {
	const [lows, highs] = [low, high].map((values) => columnValues(values, columns));
	const span = (column) => (lows[column].length && highs[column].length ? spanOf([...lows[column], ...highs[column]], top, ROWS) : null);
	return lows.flatMap((_, column) => lamps(span(column), column));
}

/**
 * The same lamps upside down in a panel of so many rows: 0 is on top and the values hang from it.
 * @example hanging([[0, 0]], 29) // [[0, 28]]
 */
export const hanging = (lit, rows) => lit.map(([column, row]) => [column, rows - 1 - row]);

/**
 * The lamps of one line of a chart. In a mirrored one the first line rises from the middle and
 * the second hangs from it.
 * @example litBy({ mirrored: false }, { at: 0, data: { mean: [0, 100] } }, 100, 2)
 */
export function litBy({ mirrored }, line, top, columns) {
	if (!mirrored) return lineLamps(line.data.mean, top, columns);
	const lit = lineLamps(line.data.mean, top, columns, HALF_ROWS);
	return line.at ? hanging(lit, MIRRORED_ROWS) : lit;
}

/** Each lamp is a stroke of no length, which the round line cap draws as a dot. */
export const lampsPath = (lit) => lit.map(([column, row]) => `M${column}.5 ${row}.5h.01`).join('');

const rowPath = (row, columns) => `M.5 ${row}.5H${columns}`;

/** Every row of the panel as one line; its dashes draw the lamps that are off. */
export const panelPath = (columns, rows = ROWS) => Array.from({ length: rows }, (_, row) => rowPath(row, columns)).join('');

/** The row of a guide on a scale of 100. */
export const guideRow = (guide) => rowOf(guide, 100, ROWS);

export const guidesPath = (columns, rows) => rows.map((row) => rowPath(row, columns)).join('');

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
