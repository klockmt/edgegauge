// What the page does with an answer, a silence, a choice of period and being hidden.
import { createPoller } from './poll.js';
import { wantedSeries } from './series.js';

class Session {
	state = { status: null, answeredAt: null, failed: false, period: '1h' };
	ticking = null;
	askedOthers = false;

	constructor({ request, history, periods, draw, hidden, now, timers }) {
		Object.assign(this, { history, periods, draw, hidden, now, timers });
		const hear = { onResult: (status) => this.answered(status), onFailure: () => this.unanswered() };
		this.poller = createPoller({ request, ...hear, timers });
	}

	show() {
		this.draw(this.state);
	}

	// History waits for a status to say which series there are, and for an agent that answers.
	askHistory() {
		const { status, failed, period } = this.state;
		if (!status || failed || this.hidden()) return;
		this.history.refresh(period, wantedSeries(status))?.then(() => {
			this.show();
			this.askOthers();
		});
	}

	// Once, one after the other: choosing another period must not wait for its first answer.
	async askOthers() {
		if (this.askedOthers) return;
		this.askedOthers = true;
		const ids = wantedSeries(this.state.status);
		const others = this.periods.filter((period) => period !== this.state.period);
		for (const period of others) await this.history.refresh(period, ids);
	}

	answered(status) {
		if (this.state.failed) this.history.expire();
		Object.assign(this.state, { status, answeredAt: this.now(), failed: false });
		this.show();
		this.askHistory();
	}

	unanswered() {
		this.state.failed = true;
		this.show();
	}

	choose(period) {
		this.state.period = period;
		this.show();
		this.askHistory();
	}

	/** Hidden, the page asks nothing; seen again, it shows the age of what it has and asks at once. */
	watch() {
		this.timers.clearInterval(this.ticking);
		if (this.hidden()) return this.poller.stop();
		this.show();
		this.poller.start();
		this.ticking = this.timers.setInterval(() => {
			this.show();
			this.askHistory();
		}, 1000);
	}
}

/**
 * `periods` are the ones to choose from, `draw(state)` shows it,
 * `hidden()` tells whether the page is seen, `now()` is `{ mono, wall }`.
 * Call `watch()` at the start and whenever the page is hidden or seen.
 * @example createSession({ request, history, periods, draw, hidden, now, timers }).watch()
 */
export const createSession = (ports) => new Session(ports);
