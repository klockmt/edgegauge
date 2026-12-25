// WCAG AA, measured on the colours of both themes in style.css.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const css = readFileSync(new URL('../style.css', import.meta.url), 'utf8');

const colours = (block) => Object.fromEntries([...block.matchAll(/--([\w-]+): (#[0-9a-f]{6})/g)].map((m) => [m[1], m[2]]));

const dark = colours(css.slice(0, css.indexOf('@media (prefers-color-scheme: light)')));
const light = colours(css.slice(css.indexOf('@media (prefers-color-scheme: light)'), css.indexOf('* { box-sizing')));

function luminance(hex) {
	const channel = (at) => {
		const c = parseInt(hex.slice(at, at + 2), 16) / 255;
		return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
	};
	return 0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5);
}

function ratio(a, b) {
	const [high, low] = [luminance(a), luminance(b)].sort((x, y) => y - x);
	return (high + 0.05) / (low + 0.05);
}

// Text on every ground it stands on: at least 4.5.
const TEXT = ['strong', 'text', 'weak', 'faint', 'warn', 'crit'];
const GROUNDS = ['page', 'band', 'fill', 'hover'];
// Signs, lines and edges that carry meaning: at least 3.
const MARKS = [
	['focus', 'page'],
	['focus', 'band'],
	['lit', 'page'],
	['lit', 'panel'],
	['focus', 'panel'],
	['faint', 'panel'],
	['warn', 'panel'],
	['crit', 'panel'],
	['lit', 'band'],
	['warn', 'on'],
	['crit', 'on'],
	['text', 'on'],
];

for (const [theme, colour] of [['dark', dark], ['light', light]]) {
	test(`${theme}: text meets AA on every ground`, () => {
		for (const ink of TEXT) {
			for (const ground of GROUNDS) {
				const measured = ratio(colour[ink], colour[ground]);
				assert.ok(measured >= 4.5, `${ink} on ${ground}: ${measured.toFixed(2)}`);
			}
		}
		assert.ok(ratio(colour.weak, colour.panel) >= 4.5, 'the labels of a chart');
		assert.ok(ratio(colour.page, colour.strong) >= 4.5, 'the chosen period');
	});

	test(`${theme}: signs and lines meet 3 to 1`, () => {
		for (const [mark, ground] of MARKS) {
			const measured = ratio(colour[mark], colour[ground]);
			assert.ok(measured >= 3, `${mark} on ${ground}: ${measured.toFixed(2)}`);
		}
	});
}

test('the light theme redefines every colour of the dark one', () => {
	assert.ok(Object.keys(dark).length >= 17);
	assert.deepEqual(Object.keys(light).sort(), Object.keys(dark).sort());
});
