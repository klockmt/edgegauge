// A speed in the unit that fits its size, kept from one second to the next.

const PREFIXES = ['k', 'M', 'G'];

/**
 * 0 is kilo, 1 mega, 2 giga. A figure takes the next unit at 1000 of the one it has, and goes back
 * only when ten times too small for it, so that traffic around a boundary does not change the unit
 * every second.
 * @example rateStep(900_000, 1) // 1, that is 0.9 M
 */
export function rateStep(value, held = 0) {
	let step = held;
	while (step < PREFIXES.length - 1 && value >= 1000 ** (step + 2)) step += 1;
	while (step > 0 && value < 1000 ** (step + 1) / 10) step -= 1;
	return step;
}

/**
 * `n(value, digits)` formats a number. A named figure remembers its unit; without a name the unit
 * follows the size alone, as for the ends of a chart's range.
 * @example createRates(n)(1500, 'B/s', 'read /') // '1.5 kB/s'
 */
export function createRates(n) {
	const held = new Map();
	return (value, unit, figure) => {
		const step = rateStep(value, held.get(figure));
		if (figure !== undefined) held.set(figure, step);
		return `${n(value / 1000 ** (step + 1), 1)} ${PREFIXES[step]}${unit}`;
	};
}
