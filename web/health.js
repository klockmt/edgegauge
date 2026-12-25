// "Is everything all right?" as a sentence. It says "all is well" only when it knows: the agent
// answered just now, listed no problem, and every figure that matters could be read.
import { isNumber } from './format.js';
import { levelOf, pluginTitle } from './problems.js';

/** Five missed polls: from here the figures are old. */
export const STALE_AFTER_S = 5;

const list = (value) => (Array.isArray(value) ? value : []);

const allNumbers = (...values) => values.every(isNumber);

function temperatureMissing(status) {
	if (status.temperatures === null) return true;
	const sensor = list(status.temperatures).some((t) => t.kind === 'cpu');
	return sensor && !isNumber(status.cpu?.temperature_c);
}

const silentPlugin = (plugin) => Boolean(plugin.failure) || (list(plugin.items).length > 0 && plugin.items.every((i) => !i.value));

/**
 * The names of what the page cannot vouch for, in the words of the page.
 * @example missingFigures({ ...status, failed_services: null }, words) // ['services']
 */
export function missingFigures(status, words) {
	const { memory, cpu, disks, network, failed_services: services } = status;
	const checks = [
		['missingCpu', !isNumber(cpu?.usage_pct)],
		['missingMemory', !allNumbers(memory?.total_bytes, memory?.used_bytes, memory?.available_bytes)],
		['missingDisk', !Array.isArray(disks) || !disks.every((d) => isNumber(d.used_pct))],
		['missingNetwork', !Array.isArray(network)],
		['missingTemperature', temperatureMissing(status)],
		['missingServices', !Array.isArray(services)],
	];
	const named = checks.filter(([, missing]) => missing).map(([key]) => words.t(key));
	return named.concat(list(status.plugins).filter(silentPlugin).map((p) => pluginTitle(p, words)));
}

function joined(parts, words) {
	return parts.length < 2 ? parts.join('') : words.t('and', { a: parts.slice(0, -1).join(', '), b: parts.at(-1) });
}

function counted(problems, words) {
	const count = (level) => problems.filter((p) => levelOf(p) === level).length;
	const bad = count('problem');
	const watch = count('attention');
	const parts = [];
	if (bad) parts.push(words.t('problemCount', { n: bad }));
	if (watch) parts.push(words.t('watchCount', { n: watch }));
	return { level: bad ? 'problem' : 'attention', title: joined(parts, words) };
}

const answer = (kind, level, title, lead = '') => ({ kind, level, title, lead });

/** What is known while the agent answers. */
function fresh(status, words) {
	const missing = missingFigures(status, words);
	const problems = list(status.problems);
	const names = joined(missing, words);
	if (problems.length) {
		const { level, title } = counted(problems, words);
		const lead = missing.length ? words.t('alsoMissing', { list: names }) : '';
		return answer(level, level, title, lead);
	}
	if (status.state !== 'ok') {
		const level = status.state === 'attention' || status.state === 'problem' ? status.state : 'attention';
		return answer(level, level, words.t('vagueTitle'), words.t('vagueLead'));
	}
	if (missing.length) return answer('unknown', 'attention', words.t('unknownTitle'), words.t('unknownLead', { list: names }));
	return answer('ok', 'ok', words.t('okTitle'), words.t('okLead'));
}

/** The figures are old: say how old, and what was wrong then, never that all is well. */
function old(status, { words, format }, ageS, failed) {
	const age = format.duration(ageS);
	if (!failed) return answer('resuming', 'unknown', words.t('resumingTitle'), words.t('resumingLead', { age }));
	const problems = list(status.problems);
	const then = problems.length ? ` ${words.t('staleProblems', { list: counted(problems, words).title })}` : '';
	return answer('stale', 'problem', words.t('staleTitle'), words.t('staleLead', { age }) + then);
}

/**
 * The answer on top of the page.
 * @example healthOf({ status: null, ageS: 0, failed: false }, say).title // 'Asking the agent…'
 */
export function healthOf({ status, ageS, failed }, say) {
	const { words } = say;
	if (!status) {
		return failed
			? answer('silent', 'problem', words.t('silentTitle'), words.t('silentLead'))
			: answer('loading', 'unknown', words.t('loadingTitle'));
	}
	if (ageS >= STALE_AFTER_S) return old(status, say, ageS, failed);
	return fresh(status, words);
}

/** How old the figures are, said even when all is well. */
export function ageLine({ status, ageS, failed }, { words, format }) {
	if (!status) return words.t(failed ? 'noAnswerYet' : 'connecting');
	if (ageS >= STALE_AFTER_S) return failed ? words.t('noAnswerFor', { age: format.duration(ageS) }) : words.t('updating');
	return ageS < 2 ? words.t('updatedNow') : words.t('updatedAgo', { age: format.duration(ageS) });
}
