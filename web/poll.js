// Asks again and again, one request at a time: a slow one is given up, never piled up on.

const gaveUp = (signal) =>
	new Promise((_, reject) => signal.addEventListener('abort', () => reject(new Error('gave up')), { once: true }));

/** One request under a time limit. Resolves to what to tell, and never rejects. */
async function attempt(controller, { request, onResult, onFailure, timers, timeoutMs }) {
	const timeout = timers.setTimeout(() => controller.abort(), timeoutMs);
	const tell = await Promise.race([request(controller.signal), gaveUp(controller.signal)]).then(
		(value) => () => onResult(value),
		(error) => () => onFailure(error),
	);
	timers.clearTimeout(timeout);
	return tell;
}

/**
 * `request(signal)` is repeated from `start()` to `stop()`, `intervalMs` after the last began.
 * @example createPoller({ request, onResult, onFailure, timers }).start()
 */
export function createPoller({ intervalMs = 1000, timeoutMs = 5000, ...options }) {
	const { timers } = options;
	// Each start and stop begins a new round: whatever an older one still has in flight is dropped.
	let round = 0;
	let waiting = null;
	let flight = null;

	async function ask(mine) {
		const began = timers.performance.now();
		flight = new AbortController();
		const tell = await attempt(flight, { ...options, timeoutMs });
		if (mine !== round) return;
		tell();
		const rest = intervalMs - (timers.performance.now() - began);
		waiting = timers.setTimeout(() => ask(mine), Math.max(0, rest));
	}

	function stop() {
		round += 1;
		timers.clearTimeout(waiting);
		flight?.abort();
	}

	function start() {
		stop();
		ask(round);
	}

	return { start, stop };
}
