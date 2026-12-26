// The list of machines a hub follows, behind the three lines of the title bar. Each is a link to the
// same page with `?machine=<id>`, so that the browser's back button and bookmarks work.
import { h } from './dom.js';
import { levelTag } from './view-parts.js';

/** The hub asks every 10 s: three misses, and what it has of a machine is old. */
export const SILENT_AFTER_S = 30;

/**
 * Where this page asks: its own agent, or the hub's copy of the machine that is chosen.
 * @example apiOf('?machine=moto-g60')('api/v1/status') // 'api/v1/machines/moto-g60/status'
 */
export function apiOf(search) {
	const id = new URLSearchParams(search).get('machine');
	return (url) => (id ? url.replace(/^api\/v1\//, `api/v1/machines/${encodeURIComponent(id)}/`) : url);
}

export const chosenOf = (search) => new URLSearchParams(search).get('machine');

export function readMachines(body) {
	if (body?.schema !== 'edgegauge.machines/v1' || !Array.isArray(body.machines)) {
		throw new Error(`machines with schema ${JSON.stringify(body?.schema)}: expected edgegauge.machines/v1`);
	}
	return body.machines;
}

/** The pixel tells whether the machine answers, as in the title bar; how it is goes beside it, with its sign. */
function lineOf({ state, age_s: age }, { words, format }) {
	if (age === null) return { answers: 'lost', said: words.t('noAnswerYet') };
	if (age > SILENT_AFTER_S) return { answers: 'lost', said: words.t('noAnswerFor', { age: format.duration(age) }) };
	return { answers: 'live', said: state === 'ok' ? words.t('machineOk') : levelTag(state, words) };
}

function machineRow(machine, chosen, say) {
	const { answers, said } = lineOf(machine, say);
	const inside = [
		h('span', { class: 'pixel', 'aria-hidden': 'true' }),
		h('span', { class: 'name' }, machine.name ?? say.words.t('thisMachine')),
		h('span', { class: 'said' }, said),
	];
	const attrs = {
		href: machine.id === null ? './' : `?machine=${encodeURIComponent(machine.id)}`,
		class: answers,
		'aria-current': machine.id === chosen ? 'page' : null,
	};
	return h('li', { key: machine.id ?? '' }, h('a', attrs, inside));
}

/** One machine is no choice: then there is nothing to open. */
export function machinesView(machines, chosen, say) {
	if (machines.length < 2) return [];
	const lines = h('svg', { viewBox: '0 0 20 20', class: 'icon', 'aria-hidden': 'true' }, h('path', { d: 'M3 5h14M3 10h14M3 15h14' }));
	const rows = machines.map((machine) => machineRow(machine, chosen, say));
	return [
		h('summary', { key: 'button', 'aria-label': say.words.t('machines'), title: say.words.t('machines') }, lines),
		h('ul', { key: 'list' }, rows),
	];
}
