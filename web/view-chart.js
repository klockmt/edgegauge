// A chart of the history: lit lamps with gaps, the lowest-to-highest band, and the range as text.
import { bandLamps, columnsFor, extent, firstRecorded, lampsPath, lineLamps, niceTop, panelPath, ROWS } from './chart.js';
import { GUIDES, guideRow, guidesPath, GUTTER, HALF_ROWS, hanging, MIRRORED_ROWS } from './chart.js';
import { isNumber } from './format.js';
import { h } from './dom.js';

const COLUMNS = ['mean', 'min', 'max'];
// The band is only drawn where a point stands for many samples.
const BAND_FROM_STEP_S = 900;

function scaled(series, scale) {
	if (!series) return null;
	const column = (name) => series[name].map((v) => (isNumber(v) ? scale(v) : null));
	return Object.fromEntries(COLUMNS.map((name) => [name, column(name)]));
}

// Without data: why there is no chart yet.
function note(model, key) {
	const { history, say } = model;
	let text = 'historyCollecting';
	if (history.state === 'unavailable') text = 'historyNone';
	else if (history.state === 'failed') text = 'historyFailed';
	return h('p', { key, class: 'note' }, say.words.t(text));
}

const rangeOf = (range, format, words, text) => words.t(text, { low: format(range.low), high: format(range.high) });

function labelOf(spec, lines, model) {
	const { words } = model.say;
	const part = (line) => [line.name, rangeOf(line.range, spec.format, words, 'chartLine')].filter(Boolean).join(' ');
	const period = words.t(`period${model.period}`);
	return words.t('chartLabel', { title: spec.title, period, lines: lines.map(part).join('; ') });
}

// In a mirrored chart the first line rises from the middle and the second hangs from it.
function litBy(line, spec, top, columns) {
	if (!spec.mirrored) return lineLamps(line.data.mean, top, columns);
	const lit = lineLamps(line.data.mean, top, columns, HALF_ROWS);
	return line.at ? hanging(lit, MIRRORED_ROWS) : lit;
}

// The rows a chart is read by, with their labels: the zero of a mirrored one, or 20, 40, 60 and 80.
const guidesOf = (spec) =>
	spec.mirrored ? [{ row: HALF_ROWS, text: '0' }] : GUIDES.map((value) => ({ row: guideRow(value), text: spec.guide(value) }));

function guidesView(spec, columns) {
	const guides = guidesOf(spec);
	const label = ({ row, text }) => h('text', { class: 'guide-label', x: -1, y: row + 0.5 }, text);
	return [h('path', { class: 'guide', d: guidesPath(columns, guides.map((g) => g.row)) }), guides.map(label)];
}

function drawing(spec, lines, top, model) {
	const band = lines.length === 1 && model.history.step >= BAND_FROM_STEP_S;
	const columns = columnsFor(model.plotWidths.get(spec.id));
	const paths = lines.flatMap((line) => [
		band ? h('path', { class: 'spread', d: lampsPath(bandLamps(line.data.min, line.data.max, top, columns)) }) : null,
		h('path', { class: `line line-${line.at}`, d: lampsPath(litBy(line, spec, top, columns)) }),
	]);
	return panel(spec, columns, { role: 'img', 'aria-label': labelOf(spec, lines, model) }, paths);
}

// The lamps that are off, the guides, and in a group of their own the ones that are lit.
function panel(spec, columns, attrs, paths) {
	const rows = spec.mirrored ? MIRRORED_ROWS : ROWS;
	const box = { class: 'plot', viewBox: `${-1 - GUTTER} -1 ${columns + 2 + GUTTER} ${rows + 2}` };
	const off = h('path', { class: 'off', d: panelPath(columns, rows) });
	const lit = h('g', { class: 'lit', 'data-columns': columns }, paths);
	return h('svg', { ...box, ...attrs }, off, guidesView(spec, columns), lit);
}

function scaleAxis(spec, lines, top, words) {
	const range = lines[0].range;
	const high = Math.max(...lines.map((l) => l.range.high));
	const text =
		lines.length === 1
			? rangeOf(range, spec.format, words, 'ranged')
			: words.t('peak', { high: spec.format(high) });
	return h('div', { class: 'axis', 'aria-hidden': 'true' }, h('span', null, spec.format(top)), h('span', null, text));
}

function timeAxis(count, model) {
	const { words, format } = model.say;
	const age = model.old ? model.ageS : 0;
	const length = format.duration(count * model.history.step + age);
	const end = age ? words.t('lastReading', { age: format.duration(age) }) : words.t('now');
	return h('div', { class: 'axis', 'aria-hidden': 'true' }, h('span', null, words.t('ago', { age: length })), h('span', null, end));
}

function coverage(lines, model) {
	const count = lines[0].data.mean.length;
	const first = Math.min(...lines.map((l) => firstRecorded(l.data.mean)).filter((i) => i >= 0));
	if (!(first > count * 0.05)) return null;
	const age = model.say.format.duration((count - first) * model.history.step);
	return h('p', { class: 'coverage' }, model.say.words.t('historySince', { age }));
}

function band(spec, lines, model) {
	const top = spec.top ?? niceTop(Math.max(spec.floor ?? 0, ...lines.map((l) => l.range.high)));
	return h(
		'div',
		{ key: `${spec.id}-chart`, class: 'band' },
		scaleAxis(spec, lines, top, model.say.words),
		drawing(spec, lines, top, model),
		timeAxis(lines[0].data.mean.length, model),
		coverage(lines, model),
	);
}

// While a period loads its panel is there, unlit, so that nothing below it jumps.
function waiting(spec, model) {
	const axis = (text) => h('div', { class: 'axis' }, h('span', null, text));
	const plot = panel(spec, columnsFor(model.plotWidths.get(spec.id)), { 'aria-hidden': 'true' }, []);
	return h('div', { key: `${spec.id}-chart`, class: 'band' }, axis(model.say.words.t('historyLoading')), plot, axis('\u00a0'));
}

function recorded(spec, model) {
	const line = ({ series, name }, at) => {
		const data = scaled(model.history.series.get(series), spec.scale ?? ((v) => v));
		return data && { at, name, data, range: extent(data) };
	};
	return spec.lines.map(line).filter((l) => l && l.range);
}

/**
 * `spec`: `{ id, title, current, format, top?, floor?, scale?, lines: [{ series, name? }] }` and
 * `mirrored: true`, or a scale of 100 and `guide`, which words the value of a guide. A figure that
 * was never read gets no chart at all.
 */
export function chartView(spec, model) {
	const lines = recorded(spec, model);
	if (lines.length) return band(spec, lines, model);
	if (!isNumber(spec.current)) return null;
	return model.history.state === 'loading' ? waiting(spec, model) : note(model, `${spec.id}-chart`);
}
