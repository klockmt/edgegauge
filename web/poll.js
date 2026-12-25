// Asks again and again, one request at a time: a slow one is given up, never piled up on.

/**
 * `request(signal)` is repeated from `start()` to `stop()`, `intervalMs` after the last began.
 * @example createPoller({ request, onResult, onFailure, timers: globalThis }).start()
 */
export function createPoller({ request, onResult, onFailure, timers, intervalMs = 1000, timeoutMs = 5000 }) {
	// Each start and stop begins a new round: whatever an older one still has in flight is dropped.
	let round = 0;
	let waiting = null;
	let flight = null;

	const deadline = (controller) =>
		new Promise((_, reject) => {
			controller.signal.addEventListener('abort', () => reject(new Error('gave up')), { once: true });
		});

	async function ask(mine) {
		const began = timers.performance.now();
		const controller = (flight = new AbortController());
		const timeout = timers.setTimeout(() => controller.abort(), timeoutMs);
		const settle = await Promise.race([request(controller.signal), deadline(controller)]).then(
			(value) => () => onResult(value),
			(error) => () => onFailure(error),
		);
		timers.clearTimeout(timeout);
		if (mine !== round) return;
		settle();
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
