// Everything the views need to draw one moment.
import { ageLine, healthOf, STALE_AFTER_S } from './health.js';
import { problemViews } from './problems.js';

const NOT_ASKED = { state: 'loading', devices: null };

/**
 * The age since an answer, on whichever clock moved more: one stops while a phone sleeps, the
 * other can be set back.
 * @example ageSeconds({ mono: 0, wall: 0 }, { mono: 4000, wall: 9000 }) // 9
 */
export function ageSeconds(since, now) {
	if (!since) return 0;
	return Math.floor(Math.max(0, now.mono - since.mono, now.wall - since.wall) / 1000);
}

/** The browser tab's title: the machine first, so that it shows in a narrow tab. */
export const pageTitle = (status) => (status?.machine.name ? `${status.machine.name}, edgegauge` : 'edgegauge');

/**
 * `state` is `{ status, answeredAt, failed, period }`, `say` is `{ words, format }`, `plotWidths` the
 * width in px of each chart drawn before, by its section's id. The views put in `charts`, by the same
 * id, what each chart was drawn from. `partitions` is what `createPartitions` holds.
 */
export function modelOf(state, say, now, history, plotWidths = new Map(), partitions = NOT_ASKED) {
	const ageS = ageSeconds(state.answeredAt, now);
	const facts = { status: state.status, failed: state.failed, ageS };
	return {
		...facts,
		say,
		period: state.period,
		history,
		plotWidths,
		charts: new Map(),
		partitions,
		old: Boolean(state.status) && ageS >= STALE_AFTER_S,
		health: healthOf(facts, say),
		ageText: ageLine(facts, say),
		problems: state.status ? problemViews(state.status, say, ageS) : [],
	};
}
