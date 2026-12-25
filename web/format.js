// Figures as text. One rule of decimals per quantity, so that the same figure always reads the same.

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
function unitTable(n, percent, size, duration) {
	return {
		count: (v) => n(v, Number.isInteger(v) ? 0 : 1),
		pct: percent,
		bytes: size,
		bytes_per_s: (v) => `${n(v / 1e6, 1)} MB/s`,
		s: duration,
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
 * Formats in the words' language; anything that is not a number reads "no data".
 * @example createFormat(words).percent(null) // 'no data'
 */
export function createFormat(words) {
	const n = numbers(words.language);
	const percentage = new Intl.NumberFormat(words.language, { style: 'percent', maximumFractionDigits: 0 });
	const or = (format) => (value) => (isNumber(value) ? format(value) : words.t('noData'));
	const percent = or((v) => percentage.format(v / 100));
	const size = or((v) => sizeOf(n, v));
	const duration = or((v) => durationOf(n, words.t, v));
	const units = unitTable(n, percent, size, duration);
	const value = (figure, unit) => {
		if (!isNumber(figure)) return words.t('noData');
		if (Object.hasOwn(units, unit)) return units[unit](figure);
		return unit ? `${n(figure, 2)} ${unit}` : n(figure, 2);
	};
	const decimal = (digits) => or((v) => n(v, digits));
	return {
		percent,
		size,
		duration,
		value,
		load: decimal(2),
		share: or((v) => `${n(v, 1)}%`),
		temperature: or(units.c),
		frequency: or(units.mhz),
		byteRate: or(units.bytes_per_s),
		bitRate: or((v) => `${n((v * 8) / 1e6, 1)} Mbit/s`),
	};
}
