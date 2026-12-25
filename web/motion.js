// What moves on the page. Everything here only decorates a change that was already drawn, so a
// browser that cannot do a part of it, or a person who asked for less motion, loses nothing.

const EASE = 'cubic-bezier(.2, .7, .2, 1)';
// Leaves at once and slows down over the last third, so that the whole line can be followed.
const SWEEP = { duration: 1500, easing: 'cubic-bezier(.35, .15, .3, 1)', fill: 'backwards' };
// The first charts wait for the page around them to appear (`arrive` in style.css).
const ARRIVAL_MS = 350;
const MOST_POINTS = 6;

/**
 * How many points the history moved to the left between two answers; 0 when it did not, or when
 * they have little in common. The last point before may still have been filling.
 * @example shiftOf([1, 2, 3, 4], [2, 3, 4, 5]) // 1
 */
export function shiftOf(before, after) {
	if (before.length !== after.length) return 0;
	const same = (by) => before.slice(by, -1).every((value, i) => value === after[i]);
	for (let by = 0; by <= Math.min(MOST_POINTS, before.length - 2); by += 1) if (same(by)) return by;
	return 0;
}

/** The width of one point of the history, in columns of lamps. */
export const pointColumns = (columns, points) => (columns - 1) / Math.max(1, points - 1);

const firstSeries = (entry) => [...entry.series.values()].find((s) => s.mean.some((v) => v !== null))?.mean ?? [];

class Motion {
	period = null;
	points = [];
	charts = new Map();

	constructor({ root, reduced, zoom }) {
		Object.assign(this, { root, reduced, zoom });
	}

	animate(element, frames, options) {
		if (!element || this.reduced()) return;
		try {
			element.animate(frames, { easing: EASE, ...options });
		} catch {
			// An older browser refuses a frame it does not know: the page is right without it.
		}
	}

	/** After each drawing: another period is zoomed to, a new point pushes the line. */
	drawn(period, entry, charts) {
		if (entry.state !== 'ok') return;
		const points = firstSeries(entry);
		if (period !== this.period) this.arrive(charts);
		else if (points !== this.points) this.slide(shiftOf(this.points, points), points.length);
		Object.assign(this, { period, points, charts });
	}

	// The first charts light up from the left, and so do all where the browser cannot zoom.
	arrive(charts) {
		if (this.reduced()) return;
		if (!this.zoom || !this.charts.size) return this.sweep();
		this.zoom.start(this.charts, charts);
		const held = [{ opacity: 0 }, { opacity: 0, offset: 0.8 }];
		this.root.querySelectorAll('.spread').forEach((band) => this.animate(band, held, { duration: 1800 }));
	}

	sweep() {
		const frames = [{ clipPath: 'inset(0 100% 0 0) view-box' }, { clipPath: 'inset(0 0 0 0) view-box' }];
		const options = { ...SWEEP, delay: this.period === null ? ARRIVAL_MS : 0 };
		this.root.querySelectorAll('.lit').forEach((lit) => this.animate(lit, frames, options));
	}

	slide(by, points) {
		if (!by) return;
		this.root.querySelectorAll('.lit').forEach((lit) => {
			const away = by * pointColumns(Number(lit.getAttribute('data-columns')), points);
			this.animate(lit, [{ transform: `translateX(${away}px)` }, { transform: 'none' }], { duration: 900 });
		});
	}

	/** An answer came: the pixel lets go of a faint square. */
	pulse(pixel) {
		if (!pixel) return;
		const { backgroundColor } = getComputedStyle(pixel);
		const frames = [{ boxShadow: `0 0 0 0 ${backgroundColor}` }, { boxShadow: '0 0 0 .3rem transparent' }];
		this.animate(pixel, frames, { duration: 800 });
	}

	/** The white block of the chosen period comes from where it was. */
	choose(from, to) {
		if (!from || !to || from === to) return;
		const [a, b] = [from, to].map((element) => element.getBoundingClientRect());
		const start = { transform: `translate(${a.left - b.left}px, ${a.top - b.top}px)` };
		this.animate(to, [start, { transform: 'none' }], { duration: 280, pseudoElement: '::before' });
	}
}

/**
 * `root` holds the charts, `reduced()` tells whether the person asked for less motion, and `zoom`
 * goes from the charts of one period to another's, or is null.
 * @example createMotion({ root: main, reduced: () => query.matches, zoom }).drawn('1h', entry, charts)
 */
export const createMotion = (ports) => new Motion(ports);
