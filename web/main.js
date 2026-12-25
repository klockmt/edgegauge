// Wires the page to the document: asks the agent while the page is seen, and draws what it knows.
import { fetchJson, readStatus } from './agent.js';
import { h, patch, reveal } from './dom.js';
import { createFormat } from './format.js';
import { createHistory } from './history.js';
import { modelOf } from './model.js';
import { createPoller } from './poll.js';
import { wantedSeries } from './series.js';
import { detailView } from './view.js';
import { titleView } from './view-top.js';
import { createWords, pickLanguage } from './words.js';

const PERIODS = ['15min', '1h', '24h', '7d'];
const HISTORY_TIMEOUT_MS = 10000;

const bar = document.getElementById('bar');
const title = document.getElementById('title');
const main = document.getElementById('detail');
const periodBox = document.getElementById('period');
// In em, so that a larger text size gives the phone's layout sooner.
const wide = matchMedia('(min-width: 56.25em) and (min-height: 31.25em)');

const state = { status: null, answeredAt: null, failed: false, period: '1h' };
let say = null;
let ticking = null;

const clock = () => ({ mono: performance.now(), wall: Date.now() });

const history = createHistory({
	fetchJson: (url) => fetchJson(url, AbortSignal.timeout(HISTORY_TIMEOUT_MS)),
	now: () => Date.now(),
});

function render() {
	const model = modelOf(state, say, clock(), history.get(state.period));
	patch(title, titleView(model));
	patch(main, detailView(model));
	main.classList.toggle('stale', model.old);
	const name = state.status?.machine.name;
	document.title = name ? `${name}, edgegauge` : 'edgegauge';
}

function askHistory() {
	if (!state.status || state.failed || document.hidden) return;
	history.refresh(state.period, wantedSeries(state.status))?.then(render);
}

function answered(status) {
	if (state.failed) history.expire();
	Object.assign(state, { status, answeredAt: clock(), failed: false });
	render();
	askHistory();
}

function unanswered() {
	state.failed = true;
	render();
}

const poller = createPoller({
	request: async (signal) => readStatus(await fetchJson('api/v1/status', signal)),
	onResult: answered,
	onFailure: unanswered,
	timers: {
		performance,
		setTimeout: (run, ms) => setTimeout(run, ms),
		clearTimeout: (id) => clearTimeout(id),
	},
});

// Hidden, the page asks nothing; seen again, it shows the age of what it has and asks at once.
function watch() {
	clearInterval(ticking);
	if (document.hidden) return poller.stop();
	render();
	poller.start();
	ticking = setInterval(() => {
		render();
		askHistory();
	}, 1000);
}

function choose(period) {
	state.period = period;
	render();
	askHistory();
}

function periodChoice(period) {
	const input = h('input', { type: 'radio', name: 'period', value: period, checked: period === state.period });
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
	// Moving an element drops the focus it holds.
	const held = periodBox.contains(document.activeElement) ? document.activeElement : null;
	if (wide.matches) bar.append(periodBox);
	else main.after(periodBox);
	held?.focus();
}

// The bar and the period control stay on screen: scrolling to a section must clear both.
function measure() {
	const root = document.documentElement.style;
	root.setProperty('--period-height', `${periodBox.offsetHeight}px`);
	root.setProperty('--bar-height', `${bar.offsetHeight}px`);
}

speak();
placePeriods();
const sizes = new ResizeObserver(measure);
[bar, periodBox].forEach((element) => sizes.observe(element));
wide.addEventListener('change', placePeriods);
periodBox.addEventListener('change', (event) => choose(event.target.value));
main.addEventListener('click', (event) => {
	const button = event.target.closest('[data-goto]');
	if (button) reveal(document, button.dataset.goto);
});
addEventListener('languagechange', () => {
	speak();
	render();
});
document.addEventListener('visibilitychange', watch);
watch();
