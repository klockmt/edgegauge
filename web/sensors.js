// Which sensors are shown at once: a real machine has dozens, most with names of the kernel.
import { isNumber } from './format.js';

export const KINDS = ['cpu', 'battery', 'charger', 'storage', 'memory'];

const warmth = (sensor) => (isNumber(sensor.temperature_c) ? sensor.temperature_c : -Number.MAX_VALUE);

/**
 * `shown`: the hottest sensor of each named kind, in the order of `KINDS`. `rest`: all others.
 * @example splitSensors([{ kind: 'other' }]) // { shown: [], rest: [{ kind: 'other' }] }
 */
export function splitSensors(sensors) {
	const hottest = (kind) => sensors.filter((s) => s.kind === kind).sort((a, b) => warmth(b) - warmth(a))[0];
	const shown = KINDS.map(hottest).filter(Boolean);
	return { shown, rest: sensors.filter((s) => !shown.includes(s)) };
}
