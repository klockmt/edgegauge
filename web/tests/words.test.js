import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import test from 'node:test';
import { TEXTS } from '../texts.js';
import { createWords, pickLanguage } from '../words.js';

const names = (text) => (text.match(/\{\w+\}/g) ?? []).sort().join();
const forms = (entry) => (typeof entry === 'string' ? [entry] : Object.values(entry));

test('every text exists in both languages, with the same {names} and plural forms', () => {
	const { en, 'pt-BR': pt } = TEXTS;
	assert.deepEqual(Object.keys(pt).sort(), Object.keys(en).sort());
	for (const key of Object.keys(en)) {
		assert.equal(typeof pt[key], typeof en[key], key);
		if (typeof en[key] !== 'string') assert.deepEqual(Object.keys(pt[key]), Object.keys(en[key]), key);
		assert.equal(forms(pt[key]).map(names).join(), forms(en[key]).map(names).join(), key);
		assert.ok(forms(en[key]).concat(forms(pt[key])).every((text) => text.trim()), key);
	}
});

test('every key the page asks for is in the table', () => {
	const folder = new URL('../', import.meta.url);
	const code = readdirSync(folder)
		.filter((file) => file.endsWith('.js'))
		.map((file) => readFileSync(new URL(file, folder), 'utf8'))
		.join('\n');
	const asked = [...code.matchAll(/\b(?:words\.)?t\('(\w+)'/g)].map((m) => m[1]);
	assert.ok(asked.length > 40);
	assert.deepEqual(asked.filter((key) => !(key in TEXTS.en)), []);
});

test('picks Portuguese or English from the browser languages, English for all others', () => {
	assert.equal(pickLanguage(['pt-PT', 'en']), 'pt-BR');
	assert.equal(pickLanguage(['fr-FR', 'pt-BR']), 'pt-BR');
	assert.equal(pickLanguage(['en-GB', 'pt-BR']), 'en');
	assert.equal(pickLanguage(['de', 'ja']), 'en');
	assert.equal(pickLanguage(undefined), 'en');
});

test('counts with the plural rules of the language', () => {
	const en = createWords('en');
	const pt = createWords('pt-BR');
	assert.equal(en.t('problemCount', { n: 1 }), '1 problem');
	assert.equal(en.t('problemCount', { n: 2 }), '2 problems');
	assert.equal(pt.t('watchCount', { n: 1 }), '1 item em atenção');
	assert.equal(pt.t('days', { n: 12 }), '12 dias');
});

test('leaves an unknown key and an unfilled name as they are', () => {
	const words = createWords('en');
	assert.equal(words.t('nothing'), 'nothing');
	assert.equal(words.t('since', {}), 'for {age}');
});

test('picks a plugin text in the language, or English', () => {
	const pt = createWords('pt-BR');
	assert.equal(pt.localized({ en: 'Phone', 'pt-BR': 'Celular' }), 'Celular');
	assert.equal(pt.localized({ en: 'Phone' }), 'Phone');
	assert.equal(pt.localized(null), '');
});
