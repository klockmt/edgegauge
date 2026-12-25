// The page's fonts: each one bundled, and none left over.
import assert from 'node:assert/strict';
import { readdirSync, readFileSync } from 'node:fs';
import test from 'node:test';

const folder = new URL('../', import.meta.url);

test('the style sheet asks for the bundled fonts and nothing else', () => {
	const css = readFileSync(new URL('style.css', folder), 'utf8');
	const asked = [...css.matchAll(/url\(([^)]+)\)/g)].map((m) => m[1]);
	const bundled = readdirSync(folder).filter((file) => file.endsWith('.woff2'));
	assert.deepEqual(asked.sort(), bundled.sort());
	assert.match(readFileSync(new URL('OFL.txt', folder), 'utf8'), /JetBrains Mono/);
});
