// The machine's detail, in the order of importance: the answer, the problems, the figures, the rest.
import { h } from './dom.js';
import { containersFold, coresFold, pluginFolds, processesFold, systemFold } from './view-folds.js';
import { cpuView, disksView, memoryView, networkView, temperatureView } from './view-metrics.js';
import { answerView, loadingView, problemsView } from './view-top.js';

function columns(model) {
	const main = h('div', { key: 'main', class: 'main' }, cpuView(model), memoryView(model), networkView(model));
	const folds = [coresFold(model), processesFold(model), containersFold(model), pluginFolds(model), systemFold(model)];
	const side = h(
		'div',
		{ key: 'side', class: 'side' },
		disksView(model),
		temperatureView(model),
		h('div', { key: 'folds', class: 'folds' }, folds),
	);
	return [main, side];
}

/**
 * Everything below the title bar. With no status yet there is only the answer.
 * @example patch(main, detailView(model))
 */
export function detailView(model) {
	const { health, status } = model;
	if (!status) return [answerView(model), health.kind === 'loading' ? loadingView() : null].filter(Boolean);
	return [answerView(model), problemsView(model), ...columns(model)].filter(Boolean);
}
