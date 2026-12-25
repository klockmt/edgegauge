import assert from 'node:assert/strict';
import test from 'node:test';
import { splitSensors } from '../sensors.js';
import { detailView } from '../view.js';
import { modelOf } from '../model.js';
import { byId, fixture, sayIn, textOf, walk } from './fakes.js';

const sensor = (name, kind, temperature_c) => ({ name, kind, temperature_c });

function temperatures(status, language = 'en') {
	const state = { status, answeredAt: { mono: 0, wall: 0 }, failed: false, period: '1h' };
	const model = modelOf(state, sayIn(language), { mono: 0, wall: 0 }, { state: 'loading', series: new Map(), step: 0 });
	return byId(detailView(model), 'sec-temperatures');
}

const folded = (section) => walk(section).find((n) => n.tag === 'details');

test('shows the hottest of each named kind, in one order, and folds the rest', () => {
	const sensors = [
		sensor('acpitz', 'other', 90),
		sensor('nvme Sensor 1', 'storage', 66),
		sensor('nvme Sensor 2', 'storage', 94),
		sensor('cpu0', 'cpu', null),
		sensor('cpu1', 'cpu', 40),
	];
	const { shown, rest } = splitSensors(sensors);
	assert.deepEqual(shown.map((s) => s.name), ['cpu1', 'nvme Sensor 2']);
	assert.deepEqual(rest.map((s) => s.name), ['acpitz', 'nvme Sensor 1', 'cpu0']);
});

test('a kind that was never read still has its row', () => {
	assert.equal(splitSensors([sensor('bat0', 'battery', null)]).shown.length, 1);
});

test('thirty sensors take five rows and one fold', () => {
	const section = temperatures(fixture('status-sensors'));
	const fold = folded(section);
	assert.match(textOf(fold), /^25 more .*cpu0-thermal 44 °C .*usb-therm no data/);
	const open = textOf(section).slice(0, textOf(section).indexOf('25 more'));
	assert.match(open, /Processor 47 °C Battery 33 °C Charger 38 °C Storage 36 °C Memory 41 °C/);
	assert.doesNotMatch(open, /-therm/);
	assert.match(textOf(temperatures(fixture('status-sensors'), 'pt-BR')), /mais 25/);
});

test('with no named kind the fold says how many sensors there are', () => {
	const status = fixture('status-ok');
	status.temperatures = [sensor('acpitz', 'other', 50)];
	assert.match(textOf(folded(temperatures(status))), /^1 sensor acpitz 50 °C$/);
});

test('with only named kinds there is nothing to fold', () => {
	assert.equal(folded(temperatures(fixture('status-ok'))), undefined);
});
