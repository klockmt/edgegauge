// A speed in the unit that fits its size, kept while the traffic only pauses.

const PREFIXES = ['k', 'M', 'G'];
/** How long a figure stays small before it takes a smaller unit. */
export const HOLD_MS = 5000;

const tooSmall = (value, step) => step > 0 && value < 1000 ** (step + 1) / 10;

/**
 * `step` is 0 for kilo, 1 mega, 2 giga. A figure takes the next unit at once, at 1000 of the one it
 * has, and goes back only after being ten times too small for it during `HOLD_MS`: bursts a second
 * apart do not change the unit each time.
 * @example rateUnit(5_000, { step: 1, lowSince: 0 }, 6000).step // 0
 */
export function rateUnit(value, held = { step: 0, lowSince: null }, at = 0) {
	let { step, lowSince } = held;
	while (step < PREFIXES.length - 1 && value >= 1000 ** (step + 2)) step += 1;
	if (!tooSmall(value, step)) return { step, lowSince: null };
	lowSince ??= at;
	if (at - lowSince < HOLD_MS) return { step, lowSince };
	while (tooSmall(value, step)) step -= 1;
	return { step, lowSince: null };
}

// While a unit is held, a second decimal keeps what is left from reading as nothing.
function written(n, value, step) {
	const scaled = value / 1000 ** (step + 1);
	return n(scaled, value > 0 && tooSmall(value, step) ? 2 : 1);
}

/**
 * `n(value, digits)` formats a number, `now()` is in milliseconds. A named figure remembers its
 * unit; without a name the unit follows the size alone, as for the ends of a chart's range.
 * @example createRates(n, now)(1500, 'B/s', 'read /') // '1.5 kB/s'
 */
export function createRates(n, now) {
	const held = new Map();
	return (value, unit, figure) => {
		const next = rateUnit(value, held.get(figure), now());
		if (figure !== undefined) held.set(figure, next);
		return `${written(n, value, next.step)} ${PREFIXES[next.step]}${unit}`;
	};
}
