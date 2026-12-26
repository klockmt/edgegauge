// Wires the page to the document: asks the agent while the page is seen, and draws what it knows.
import { fetchJson, fetchStatus } from './agent.js';
import { h, keepingFocus, patch, reveal } from './dom.js';
import { createFormat } from './format.js';
import { createHistory, createHold } from './history.js';
import { apiOf, chosenOf, machinesView, readMachines } from './machines.js';
import { modelOf, pageTitle } from './model.js';
import { createMotion } from './motion.js';
import { createPartitions } from './partitions.js';
import { createSession } from './session.js';
import { detailView } from './view.js';
import { titleView } from './view-top.js';
import { createWords, pickLanguage } from './words.js';
import { createZoom } from './zoom.js';

const PERIODS = ['10min', '1h', '24h', '7d'];
const HISTORY_TIMEOUT_MS = 10000;
const MACHINES_EVERY_MS = 10000;

const bar = document.getElementById('bar');
const title = document.getElementById('title');
const main = document.getElementById('detail');
const machinesBox = document.getElementById('machines');
const periodBox = document.getElementById('period');
// In em, so that a larger text size gives the phone's layout sooner.
const wide = matchMedia('(min-width: 56.25em) and (min-height: 31.25em)');

const lessMotion = matchMedia('(prefers-reduced-motion: reduce)');
const zoom = createZoom({ root: main, nextFrame: (run) => requestAnimationFrame(run), screenHeight: () => innerHeight });
const motion = createMotion({
	root: main,
	reduced: () => lessMotion.matches,
	zoom: CSS.supports('d', 'path("M0 0")') ? zoom : null,
});

let say = null;

const clock = () => ({ mono: performance.now(), wall: Date.now() });

const api = apiOf(location.search);
const patient = { fetchJson: (url) => fetchJson(api(url), AbortSignal.timeout(HISTORY_TIMEOUT_MS)), now: () => Date.now() };
const history = createHistory(patient);
const partitions = createPartitions(patient);

const hold = createHold();
let plotWidths = new Map();

// The lamps of a chart keep their size, so their number depends on the width the chart got.
function measurePlots() {
	const before = plotWidths;
	const width = (plot) => [plot.closest('.metric').id, Math.round(plot.getBoundingClientRect().width)];
	plotWidths = new Map(Array.from(main.querySelectorAll('.plot'), width));
	return [...plotWidths].some(([id, px]) => before.get(id) !== px);
}

function render(state) {
	const { period, entry } = hold(state.period, history.get(state.period));
	const draw = () => modelOf({ ...state, period }, say, clock(), entry, plotWidths, partitions.held);
	let model = draw();
	patch(title, titleView(model));
	patch(main, detailView(model));
	if (measurePlots()) {
		model = draw();
		patch(main, detailView(model));
	}
	main.classList.toggle('stale', model.old);
	document.title = pageTitle(state.status);
	motion.drawn(period, entry, model.charts);
	if (main.querySelector('#sec-partitions[open]')) partitions.refresh()?.then(() => session.show());
}

const session = createSession({
	request: async (signal) => {
		const answer = await fetchStatus(api('api/v1/status'), signal);
		if (answer.ageS === 0) motion.pulse(title.querySelector('.pixel'));
		return answer;
	},
	history,
	periods: PERIODS,
	draw: render,
	hidden: () => document.hidden,
	now: clock,
	timers: {
		performance,
		setTimeout: (run, ms) => setTimeout(run, ms),
		clearTimeout: (id) => clearTimeout(id),
		setInterval: (run, ms) => setInterval(run, ms),
		clearInterval: (id) => clearInterval(id),
	},
});

function periodChoice(period) {
	const input = h('input', { type: 'radio', name: 'period', value: period, checked: period === session.state.period });
	return h('label', { key: period }, input, h('span', null, say.words.t(`period${period}`)));
}

function speak() {
	const words = createWords(pickLanguage(navigator.languages));
	say = { words, format: createFormat(words) };
	document.documentElement.lang = words.language;
	const legend = h('legend', { class: 'sr-only' }, words.t('periodLegend'));
	patch(periodBox, [legend, ...PERIODS.map(periodChoice)]);
}

// Tab follows what is seen: in the bar on a wide screen, after the content where it sits below.
function placePeriods() {
	keepingFocus(periodBox, () => (wide.matches ? machinesBox.before(periodBox) : main.after(periodBox)));
}

// The bar and the period control stay on screen: scrolling to a section must clear both.
function measure() {
	const root = document.documentElement.style;
	root.setProperty('--period-height', `${periodBox.offsetHeight}px`);
	root.setProperty('--bar-height', `${bar.offsetHeight}px`);
}

// Without a list the page goes on as that of one machine.
async function listMachines() {
	if (document.hidden) return;
	const asked = fetchJson('api/v1/machines', AbortSignal.timeout(HISTORY_TIMEOUT_MS));
	const machines = await asked.then(readMachines).catch(() => null);
	if (machines) patch(machinesBox, machinesView(machines, chosenOf(location.search), say));
}

function closeMachines(event) {
	const leaves = event.type === 'keydown' ? event.key === 'Escape' : !machinesBox.contains(event.target);
	if (!machinesBox.open || !leaves) return;
	const held = machinesBox.contains(document.activeElement);
	machinesBox.open = false;
	if (held) machinesBox.querySelector('summary').focus();
}

speak();
placePeriods();
listMachines();
setInterval(listMachines, MACHINES_EVERY_MS);
['click', 'keydown'].forEach((type) => addEventListener(type, closeMachines));
const sizes = new ResizeObserver(measure);
[bar, periodBox].forEach((element) => sizes.observe(element));
wide.addEventListener('change', placePeriods);
const labelOfPeriod = (period) => periodBox.querySelector(`input[value="${period}"] + span`);
periodBox.addEventListener('change', (event) => {
	motion.choose(labelOfPeriod(session.state.period), event.target.nextElementSibling);
	session.choose(event.target.value);
});
// A fold opened to show a problem opens at once; from then on it moves like the others.
main.addEventListener(
	'toggle',
	(event) => {
		event.target.removeAttribute('data-at-once');
		if (event.target.id === 'sec-partitions') session.show();
	},
	true,
);
main.addEventListener('click', (event) => {
	const button = event.target.closest('[data-goto]');
	if (button) reveal(document, button.dataset.goto);
});
addEventListener('resize', () => session.show());
addEventListener('languagechange', () => {
	speak();
	session.show();
});
document.addEventListener('visibilitychange', () => {
	session.watch();
	listMachines();
});
session.watch();
