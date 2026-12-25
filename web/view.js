// The machine's detail, in the order of importance: the answer, the problems, the figures, the rest.
import { h } from './dom.js';
import { containersFold, coresFold, partitionsFold, pluginFolds, processesFold, systemFold } from './view-folds.js';
import { cpuView, disksView, memoryView, networkView, temperatureView } from './view-metrics.js';
import { answerView, loadingView, problemsView } from './view-top.js';

function columns(model) {
	const cores = h('div', { key: 'cores', class: 'folds' }, coresFold(model));
	const main = h('div', { key: 'main', class: 'main' }, cpuView(model), cores, memoryView(model), networkView(model));
	const folds = [processesFold(model), containersFold(model), pluginFolds(model), systemFold(model)];
	const side = h(
		'div',
		{ key: 'side', class: 'side' },
		disksView(model),
		h('div', { key: 'partitions', class: 'folds' }, partitionsFold(model)),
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
