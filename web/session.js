// What the page does with an answer, a silence, a choice of period and being hidden.
import { STALE_AFTER_S } from './health.js';
import { createPoller } from './poll.js';
import { wantedSeries } from './series.js';

class Session {
	state = { status: null, answeredAt: null, failed: false, period: '1h' };
	/** Whether the last request was answered, be it by a hub for a machine that is silent. */
	heard = false;
	ticking = null;
	askedOthers = false;

	constructor({ request, history, periods, draw, hidden, now, timers }) {
		Object.assign(this, { history, periods, draw, hidden, now, timers });
		const hear = { onResult: (answer) => this.answered(answer), onFailure: () => this.unanswered() };
		this.poller = createPoller({ request, ...hear, timers });
	}

	show() {
		this.draw(this.state);
	}

	// History waits for a status to say which series there are, and for an agent that answers.
	askHistory() {
		const { status, period } = this.state;
		if (!status || !this.heard || this.hidden()) return;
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

	answered({ status, ageS }) {
		if (this.state.failed && !this.heard) this.history.expire();
		this.heard = true;
		const { mono, wall } = this.now();
		const answeredAt = { mono: mono - ageS * 1000, wall: wall - ageS * 1000 };
		Object.assign(this.state, { status, answeredAt, failed: ageS >= STALE_AFTER_S });
		this.show();
		this.askHistory();
	}

	unanswered() {
		this.state.failed = true;
		this.heard = false;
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
 * `request` answers `{ status, ageS }`, `periods` are the ones to choose from, `draw(state)` shows it,
 * `hidden()` tells whether the page is seen, `now()` is `{ mono, wall }`.
 * Call `watch()` at the start and whenever the page is hidden or seen.
 * @example createSession({ request, history, periods, draw, hidden, now, timers }).watch()
 */
export const createSession = (ports) => new Session(ports);
