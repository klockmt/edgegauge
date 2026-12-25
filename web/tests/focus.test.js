// The focus ring is for the keyboard: a touch or a click leaves no mark.
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

const css = readFileSync(new URL('../style.css', import.meta.url), 'utf8');

test('only the keyboard gets a focus ring, and a touch no highlight', () => {
	assert.doesNotMatch(css, /:focus(?!-visible)/);
	assert.match(css, /:focus-visible \{ outline: 2px solid/);
	assert.match(css, /-webkit-tap-highlight-color: transparent/);
});
