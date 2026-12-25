// The history of each period, asked for as often as it can change and no more.
import { historyUrls } from './series.js';

const REFRESH_S = { '15min': 10, '1h': 60, '24h': 300, '7d': 300 };
const RETRY_S = 10;

const emptyEntry = () => ({ state: 'loading', series: new Map(), step: 0, fetchedAt: 0, nextAt: 0, ids: '', busy: false });

function merged(answers) {
	const series = new Map();
	answers.forEach((a) => a.series.forEach((s) => series.set(s.id, s)));
	return series;
}

/**
 * `fetchJson(url)` answers the body, or throws an error with the HTTP `status`.
 * @example createHistory({ fetchJson, now: Date.now }).refresh('1h', ids)
 */
export function createHistory({ fetchJson, now }) {
	const entries = new Map();
	const entryOf = (period) => entries.get(period) ?? entries.set(period, emptyEntry()).get(period);

	async function load(entry, period, ids) {
		try {
			const answers = await Promise.all(historyUrls(period, ids).map((url) => fetchJson(url)));
			const step = answers[0]?.step_s ?? 0;
			Object.assign(entry, { state: 'ok', series: merged(answers), step, fetchedAt: now() });
			entry.nextAt = now() + REFRESH_S[period] * 1000;
		} catch (error) {
			// 503 is the agent saying it has no history; anything else may pass.
			entry.state = error.status === 503 ? 'unavailable' : 'failed';
			entry.nextAt = now() + RETRY_S * 1000;
		}
		entry.busy = false;
	}

	/** Asks only when the answer held is due, or the series changed. Resolves when done. */
	function refresh(period, ids) {
		const entry = entryOf(period);
		const key = ids.join(' ');
		if (entry.busy || (entry.ids === key && now() < entry.nextAt)) return null;
		Object.assign(entry, { busy: true, ids: key });
		return load(entry, period, ids);
	}

	/** After the agent was away, what is held is due again. */
	const expire = () => entries.forEach((entry) => (entry.nextAt = 0));

	return { refresh, expire, get: entryOf };
}
