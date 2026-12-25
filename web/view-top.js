// What comes first: the machine and the age of its figures, the answer, and the problems.
import { h } from './dom.js';
import { STALE_AFTER_S } from './health.js';
import { icon, levelWord } from './view-parts.js';

// Green while answers come, red once they stopped; before the first one there is nothing to tell.
function contactOf({ status, ageS, failed }) {
	if (status && ageS < STALE_AFTER_S) return 'live';
	return failed ? 'lost' : 'waiting';
}

export function titleView(model) {
	const { status, say, ageText } = model;
	const name = status ? (status.machine.name ?? say.words.t('thisMachine')) : 'edgegauge';
	return [
		h('p', { class: 'machine-name' }, name),
		h('p', { class: `state ${contactOf(model)}` }, h('span', { class: 'pixel', 'aria-hidden': 'true' }), h('span', null, ageText)),
	];
}

export function answerView({ health }) {
	const sign = health.kind === 'loading' || health.kind === 'resuming' ? null : icon(health.level);
	return h(
		'div',
		{ key: 'answer', class: `answer ${health.level}` },
		h('h1', { 'aria-live': 'polite' }, sign, h('span', null, health.title)),
		health.lead ? h('p', { class: 'lead' }, health.lead) : null,
	);
}

function problemRow(problem, words) {
	const inside = [
		icon(problem.level),
		h('span', { class: 'what' }, problem.what),
		h('span', { class: 'since' }, problem.since),
		h('span', { class: 'why' }, h('b', null, `${levelWord(problem.level, words)}: `), problem.why),
	];
	const row = problem.target
		? h('button', { type: 'button', class: 'row', 'data-goto': problem.target }, inside)
		: h('div', { class: 'row' }, inside);
	return h('li', { key: problem.key, class: problem.level }, row);
}

export function problemsView({ problems, say }) {
	if (!problems.length) return null;
	return h(
		'ul',
		{ key: 'problems', class: 'problems' },
		problems.map((p) => problemRow(p, say.words)),
	);
}

/** Still grey lines while the first answer is on its way. */
export const loadingView = () => h('div', { key: 'ghost', class: 'ghost', 'aria-hidden': 'true' }, [1, 2, 3].map(() => h('span', null)));
