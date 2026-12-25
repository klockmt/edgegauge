import assert from 'node:assert/strict';
import test from 'node:test';
import { h, patch, reveal } from '../dom.js';
import { FakeDocument } from './fakes.js';

const page = () => new FakeDocument();
const names = (element) => element.childNodes.map((c) => c.localName ?? c.data);

test('text goes in as text, whatever it holds', () => {
	const { body } = page();
	patch(body, [h('p', null, '<img src=x onerror=alert(1)>', 5, null, false, '')]);
	const [paragraph] = body.childNodes;
	assert.deepEqual(names(paragraph), ['<img src=x onerror=alert(1)>', '5']);
	assert.ok(paragraph.childNodes.every((c) => c.nodeType === 3));
});

test('patching keeps the elements and changes only what differs', () => {
	const { body } = page();
	patch(body, [h('p', { class: 'a', id: 'x' }, 'one')]);
	const [before] = body.childNodes;
	const [text] = before.childNodes;
	patch(body, [h('p', { id: 'x', hidden: true }, 'two')]);
	assert.equal(body.childNodes[0], before);
	assert.equal(before.childNodes[0], text);
	assert.equal(text.data, 'two');
	assert.deepEqual([...before.attributes], [['id', 'x'], ['hidden', '']]);
	patch(body, []);
	assert.equal(body.childNodes.length, 0);
});

test('a new part does not move or replace the keyed ones around it', () => {
	const { body } = page();
	const fold = (key) => h('details', { key, id: key });
	patch(body, [fold('a'), fold('c')]);
	const [a, c] = body.childNodes;
	a.open = true;
	patch(body, [fold('a'), h('p', { key: 'new' }), fold('c')]);
	assert.deepEqual([body.childNodes[0], body.childNodes[2]], [a, c]);
	assert.ok(a.open);
	patch(body, [fold('c')]);
	assert.deepEqual(body.childNodes, [c]);
	patch(body, [fold('b'), fold('c')]);
	patch(body, [fold('c'), fold('b')]);
	assert.deepEqual(body.childNodes.map((n) => n.attributes.get('id')), ['c', 'b']);
});

test('draws SVG in its namespace and sets widths from script', () => {
	const { body } = page();
	patch(body, [h('svg', null, h('path', { d: 'M0 0' })), h('span', { width: '40%' })]);
	const [svg, span] = body.childNodes;
	assert.equal(svg.childNodes[0].namespaceURI, 'http://www.w3.org/2000/svg');
	assert.equal(span.style.width, '40%');
	assert.equal(span.attributes.size, 0);
});

test('reveal opens the section, scrolls to it and focuses it', () => {
	const document = page();
	patch(document.body, [h('details', { id: 'fold' }, h('summary', null), h('div', { id: 'row' }))]);
	const [fold] = document.body.childNodes;
	const [summary, row] = fold.childNodes;
	reveal(document, 'row');
	assert.ok(fold.open);
	assert.deepEqual(row.calls, ['scroll', 'focus']);
	reveal(document, 'fold');
	assert.deepEqual(summary.calls, ['scroll', 'focus']);
	reveal(document, 'gone');
});
