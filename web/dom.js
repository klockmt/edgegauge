// Views describe the page as plain objects; `patch` makes the document match, keeping the elements
// that are there, so that focus and opened sections survive the once-a-second update.
// Text goes in as text nodes only: no name from the API is ever read as HTML.

const SVG = 'http://www.w3.org/2000/svg';
const applied = new WeakMap();

/**
 * One element. `key` keeps it apart from its neighbours; `width` is set from script (the CSP
 * refuses a `style` attribute).
 * @example h('p', { class: 'lead' }, 'Nothing asks for attention.')
 */
export function h(tag, attrs, ...children) {
	const { key = null, ...rest } = attrs ?? {};
	const kept = children.flat(Infinity).filter((c) => c !== null && c !== undefined && c !== false && c !== '');
	return { tag, key, attrs: rest, children: kept.map((c) => (typeof c === 'object' ? c : String(c))) };
}

function matches(element, node) {
	if (!element) return false;
	if (typeof node === 'string') return element.nodeType === 3;
	return element.localName === node.tag && (applied.get(element)?.key ?? null) === node.key;
}

function setAttribute(element, name, value) {
	if (name === 'width' && element.namespaceURI !== SVG) element.style.width = value ?? '';
	else if (value === null || value === undefined || value === false) element.removeAttribute(name);
	else element.setAttribute(name, value === true ? '' : String(value));
}

// `open` on <details> is never in a view, so what the person opened stays open.
function update(element, node) {
	if (typeof node === 'string') {
		if (element.data !== node) element.data = node;
		return;
	}
	const before = applied.get(element)?.attrs ?? {};
	Object.keys(before).forEach((name) => name in node.attrs || setAttribute(element, name, null));
	Object.entries(node.attrs).forEach(([name, value]) => before[name] !== value && setAttribute(element, name, value));
	applied.set(element, node);
	patch(element, node.children);
}

function create(parent, node) {
	const document = parent.ownerDocument;
	if (typeof node === 'string') return document.createTextNode(node);
	const inSvg = node.tag === 'svg' || parent.namespaceURI === SVG;
	return inSvg ? document.createElementNS(SVG, node.tag) : document.createElement(node.tag);
}

function findLater(parent, node, from) {
	if (typeof node === 'string' || node.key === null) return null;
	for (let i = from + 1; i < parent.childNodes.length; i += 1) {
		if (matches(parent.childNodes[i], node)) return parent.childNodes[i];
	}
	return null;
}

// Keyed elements that are gone leave first, so that the ones that stay are never moved.
function dropGone(parent, nodes) {
	const keys = new Set(nodes.map((n) => n.key));
	Array.from(parent.childNodes).forEach((child) => {
		const key = applied.get(child)?.key ?? null;
		if (key !== null && !keys.has(key)) child.remove();
	});
}

function place(parent, node, at) {
	const current = parent.childNodes[at] ?? null;
	const found = matches(current, node) ? current : findLater(parent, node, at);
	const element = found ?? create(parent, node);
	if (element !== current) parent.insertBefore(element, current);
	update(element, node);
}

/** Makes the children of `parent` what `nodes` describe. */
export function patch(parent, nodes) {
	dropGone(parent, nodes);
	nodes.forEach((node, at) => place(parent, node, at));
	while (parent.childNodes.length > nodes.length) parent.childNodes[parent.childNodes.length - 1].remove();
}

/** Opens what hides the element of this id, scrolls to it and moves the focus there. */
export function reveal(document, id) {
	const found = document.getElementById(id);
	if (!found) return;
	const fold = found.closest('details');
	if (fold) {
		// Its full height must be there to scroll to.
		if (!fold.open) fold.setAttribute('data-at-once', '');
		fold.open = true;
	}
	const target = found.localName === 'details' ? found.querySelector('summary') : found;
	target.scrollIntoView({ block: 'start' });
	target.focus({ preventScroll: true });
}

/** Runs `move`, which puts `element` elsewhere in the document, and gives back the focus it held. */
export function keepingFocus(element, move) {
	const active = element.ownerDocument.activeElement;
	const held = element.contains(active) ? active : null;
	move();
	held?.focus();
}
