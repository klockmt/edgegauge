// The pieces the views share: signs, the word of a level, and a list of name and value.
import { h } from './dom.js';

const ICONS = {
	open: 'M8 5l5 5-5 5',
	ok: 'M4.5 10.5l3.7 3.7 7.3-8',
	attention: 'M10 3.2 17.4 16.3H2.6zM10 8v3.8M10 13.9v.2',
	problem: 'M6.9 2.8h6.2l4.1 4.1v6.2l-4.1 4.1H6.9l-4.1-4.1V6.9zM10 6.4v4.4M10 13.3v.2',
};

export const icon = (name) =>
	h('svg', { class: `icon icon-${name}`, viewBox: '0 0 20 20', 'aria-hidden': 'true' }, h('path', { d: ICONS[name] }));

export const levelWord = (level, words) => words.t(level === 'problem' ? 'levelProblem' : 'levelAttention');

const RANK = { problem: 2, attention: 1 };

/** The worst of some levels, or null when none asks for anything. */
export function worst(levels) {
	const found = levels.filter((l) => Object.hasOwn(RANK, l)).sort((a, b) => RANK[b] - RANK[a]);
	return found[0] ?? null;
}

/** The sign and the word of a level: never colour alone. */
export const levelTag = (level, words) =>
	level ? h('span', { class: `tag ${level}` }, icon(level), h('span', null, levelWord(level, words))) : null;

/** The worst level among the problems of a section, narrowed by `match` when given. */
export const sectionLevel = (model, section, match = () => true) =>
	worst((model.status.problems ?? []).filter((p) => p.section === section && match(p)).map((p) => (p.level === 'attention' ? 'attention' : 'problem')));

/** Rows of `{ name, value, id?, level? }` as a description list. */
export function pairs(rows, words) {
	const row = ({ name, value, id, level }) =>
		h(
			'div',
			{ key: id ?? name, id, tabindex: id ? '-1' : null, class: level },
			h('dt', null, name),
			h('dd', null, h('span', null, value), levelTag(level, words)),
		);
	return h('dl', { class: 'pairs', key: 'pairs' }, rows.map(row));
}
