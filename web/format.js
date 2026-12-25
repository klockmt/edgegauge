// Figures as text. One rule of decimals per quantity, so that the same figure always reads the same.

import { createRates } from './rates.js';

const BINARY = ['B', 'KB', 'MB', 'GB', 'TB', 'PB'];
const SIZE_DIGITS = [0, 0, 0, 1, 1, 1];

export const isNumber = (value) => typeof value === 'number' && Number.isFinite(value);

function numbers(language) {
	const cache = new Map();
	return (value, digits) => {
		if (!cache.has(digits)) {
			const options = { minimumFractionDigits: digits, maximumFractionDigits: digits };
			cache.set(digits, new Intl.NumberFormat(language, options));
		}
		return cache.get(digits).format(value);
	};
}

function sizeOf(n, bytes) {
	let step = 0;
	while (Math.abs(bytes) >= 1024 ** (step + 1) && step < BINARY.length - 1) step += 1;
	return `${n(bytes / 1024 ** step, SIZE_DIGITS[step])} ${BINARY[step]}`;
}

/** Whole minutes and hours, days from two days on. */
function durationOf(n, t, seconds) {
	const s = Math.max(0, Math.floor(seconds));
	if (s < 60) return `${n(s, 0)} s`;
	if (s < 3600) return `${n(Math.floor(s / 60), 0)} min`;
	if (s >= 172800) return t('days', { n: Math.floor(s / 86400) });
	const minutes = Math.floor((s % 3600) / 60);
	const hours = `${n(Math.floor(s / 3600), 0)} h`;
	return minutes ? `${hours} ${n(minutes, 0)} min` : hours;
}

/** Each unit of the API: a unit a newer agent sends is shown with its own name. */
function unitTable(n, words, rate) {
	const percentage = new Intl.NumberFormat(words.language, { style: 'percent', maximumFractionDigits: 0 });
	return {
		count: (v) => n(v, Number.isInteger(v) ? 0 : 1),
		pct: (v) => percentage.format(v / 100),
		bytes: (v) => sizeOf(n, v),
		// A plugin's speed has no name to remember a unit by.
		bytes_per_s: (v) => rate(v, 'B/s'),
		s: (v) => durationOf(n, words.t, v),
		ms: (v) => `${n(v, 0)} ms`,
		c: (v) => `${n(v, 0)} °C`,
		mhz: (v) => `${n(v, 0)} MHz`,
		v: (v) => `${n(v, 2)} V`,
		a: (v) => `${n(v, 2)} A`,
		w: (v) => `${n(v, 1)} W`,
		wh: (v) => `${n(v, 1)} Wh`,
	};
}

/**
 * Formats in the words' language; anything that is not a number reads "no data". `byteRate` and
 * `bitRate` take the figure's name as well, to keep its unit; `now()` times how long.
 * @example createFormat(words).bitRate(500, 'rx eth0') // '4.0 kbit/s'
 */
export function createFormat(words, now = () => performance.now()) {
	const n = numbers(words.language);
	const rate = createRates(n, now);
	const units = unitTable(n, words, rate);
	const or = (format) => (value, figure) => (isNumber(value) ? format(value, figure) : words.t('noData'));
	const other = (unit) => or((v) => (unit ? `${n(v, 2)} ${unit}` : n(v, 2)));
	// A plugin's value: what the API's unit names, or a unit a newer agent sends.
	const value = (figure, unit) => (Object.hasOwn(units, unit) ? or(units[unit]) : other(unit))(figure);
	const named = { percent: 'pct', size: 'bytes', duration: 's', temperature: 'c', frequency: 'mhz' };
	const byName = Object.fromEntries(Object.entries(named).map(([name, unit]) => [name, or(units[unit])]));
	const byteRate = or((v, figure) => rate(v, 'B/s', figure));
	const bitRate = or((v, figure) => rate(v * 8, 'bit/s', figure));
	return { ...byName, value, byteRate, bitRate, load: or((v) => n(v, 2)), share: or((v) => `${n(v, 1)}%`) };
}
