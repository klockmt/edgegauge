// A problem of the API in words: what, why, how bad, and which part of the page shows it.
// The API sends codes, so anything a newer agent adds is shown generically.
import { isNumber } from './format.js';

export const levelOf = (problem) => (problem.level === 'attention' ? 'attention' : 'problem');

const list = (value) => (Array.isArray(value) ? value : []);

function itemOf(status, problem) {
	const plugin = list(status.plugins).find((p) => p.id === problem.plugin);
	const item = list(plugin?.items).find((i) => i.id === problem.subject);
	return { plugin, item };
}

/**
 * A plugin's value as text: a number with its unit, yes or no, or its own words.
 * @example valueText({ type: 'boolean', boolean: true }, words, format) // 'yes'
 */
export function valueText(value, words, format) {
	if (!value) return words.t('noData');
	if (value.type === 'number') return format.value(value.number, value.unit);
	if (value.type === 'boolean') return words.t(value.boolean ? 'yes' : 'no');
	if (value.type === 'text') return words.localized(value.text) || words.t('noData');
	return words.t('cannotShow');
}

const FAILURES = {
	timeout: 'failTimeout',
	exit_status: 'failExit',
	output_too_large: 'failLarge',
	invalid: 'failInvalid',
	stale: 'failStale',
};

export const failureText = (failure, words) => words.t(Object.hasOwn(FAILURES, failure) ? FAILURES[failure] : 'failOther');

export const pluginTitle = (plugin, words) => words.localized(plugin?.title) || String(plugin?.id ?? '');

function diskUsed(problem, status, { words, format }) {
	const disk = list(status.disks).find((d) => d.mount === problem.subject);
	const pct = format.percent(problem.value);
	const left = disk?.available_bytes;
	const why = isNumber(left) ? words.t('diskLeft', { pct, size: format.size(left) }) : words.t('diskUsed', { pct });
	return { what: words.t('diskNamed', { mount: problem.subject ?? '' }), why };
}

function memoryLow(problem, status, { words, format }) {
	const pct = format.percent(problem.value);
	const free = status.memory?.available_bytes;
	const why = isNumber(free) ? words.t('memoryLowSize', { pct, size: format.size(free) }) : words.t('memoryLow', { pct });
	return { what: words.t('memory'), why };
}

function pluginItem(problem, status, { words, format }) {
	const { plugin, item } = itemOf(status, problem);
	const what = words.localized(item?.label) || String(problem.subject ?? '');
	if (item?.value) return { what, why: valueText(item.value, words, format) };
	if (isNumber(problem.value)) return { what, why: format.value(problem.value, problem.unit) };
	return { what, why: words.t('pluginItemBare', { title: pluginTitle(plugin, words) }) };
}

function pluginFailed(problem, status, { words }) {
	const plugin = list(status.plugins).find((p) => p.id === problem.plugin);
	const what = pluginTitle(plugin, words) || String(problem.plugin ?? '');
	return { what, why: failureText(plugin?.failure, words) };
}

function unknown(problem, status, { words, format }) {
	const what = words.t('unknownProblem', { code: String(problem.code) });
	const value = isNumber(problem.value) ? format.value(problem.value, problem.unit) : null;
	const why = [problem.subject, value].filter(Boolean).join(', ') || words.t('needsAttention');
	return { what, why };
}

const WORDING = {
	disk_used: diskUsed,
	memory_available: memoryLow,
	service_failed: (problem, status, { words }) => ({ what: String(problem.subject ?? ''), why: words.t('serviceFailed') }),
	plugin_item: pluginItem,
	plugin_failed: pluginFailed,
};

function pluginTarget(problem, status) {
	const plugins = list(status.plugins);
	const at = plugins.findIndex((p) => p.id === problem.plugin);
	if (at < 0) return null;
	const item = list(plugins[at].items).findIndex((i) => i.id === problem.subject);
	return item < 0 ? `sec-plugin-${at}` : `item-${at}-${item}`;
}

const TARGETS = {
	cpu: () => 'sec-cpu',
	memory: () => 'sec-memory',
	network: () => 'sec-network',
	temperatures: () => 'sec-temperatures',
	processes: () => 'sec-processes',
	services: () => 'sec-services',
	system: () => 'sec-system',
	containers: (problem, status) => (list(status.containers).length ? 'sec-containers' : null),
	disks: (problem, status) => `sec-disk-${Math.max(0, list(status.disks).findIndex((d) => d.mount === problem.subject))}`,
	plugins: pluginTarget,
};

/** The id of the element that shows the problem, or null for a section this page does not have. */
export function targetOf(problem, status) {
	return Object.hasOwn(TARGETS, problem.section) ? TARGETS[problem.section](problem, status) : null;
}

/**
 * The problems of a status, the worst first, ready to show. `ageS` is how old the status is.
 * @example problemViews(status, { words, format }, 0)[0].target // 'sec-disk-0'
 */
export function problemViews(status, say, ageS) {
	const view = (problem) => {
		const wording = Object.hasOwn(WORDING, problem.code) ? WORDING[problem.code] : unknown;
		const since = isNumber(problem.since_s) ? say.words.t('since', { age: say.format.duration(problem.since_s + ageS) }) : '';
		return {
			...wording(problem, status, say),
			key: ['problem', problem.code, problem.plugin, problem.subject].join(' '),
			level: levelOf(problem),
			since,
			target: targetOf(problem, status),
		};
	};
	const rank = (p) => (p.level === 'problem' ? 0 : 1);
	return list(status.problems).map(view).sort((a, b) => rank(a) - rank(b));
}
