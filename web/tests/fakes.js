// Stand-ins for the browser, and the fixtures. `scripts/check` runs this file as a test too: it
// only declares.
import { readFileSync } from 'node:fs';
import { createFormat } from '../format.js';
import { createWords } from '../words.js';

export const fixture = (name) => JSON.parse(readFileSync(new URL(`../../fixtures/${name}.json`, import.meta.url), 'utf8'));

export function sayIn(language, now) {
	const words = createWords(language);
	return { words, format: createFormat(words, now) };
}

/** Time that moves only when told to, with the timers that hang on it. */
export class FakeTimers {
	constructor() {
		this.at = 0;
		this.queue = new Map();
		this.next = 1;
		this.performance = { now: () => this.at };
	}

	setTimeout(run, ms) {
		this.queue.set(this.next, { run, due: this.at + ms });
		return this.next++;
	}

	setInterval(run, ms) {
		this.queue.set(this.next, { run, due: this.at + ms, every: ms });
		return this.next++;
	}

	clearInterval(id) {
		this.queue.delete(id);
	}

	clearTimeout(id) {
		this.queue.delete(id);
	}

	async pass(ms) {
		const end = this.at + ms;
		for (;;) {
			await settled();
			const [id, timer] = [...this.queue].filter(([, t]) => t.due <= end).sort((a, b) => a[1].due - b[1].due)[0] ?? [];
			if (!timer) break;
			this.queue.delete(id);
			if (timer.every) this.queue.set(id, { ...timer, due: timer.due + timer.every });
			this.at = timer.due;
			timer.run();
		}
		this.at = end;
		await settled();
	}
}

/** Lets every promise that can resolve do so. */
export const settled = () => new Promise((resolve) => setImmediate(resolve));

export class FakeText {
	constructor(data, ownerDocument) {
		Object.assign(this, { nodeType: 3, data, ownerDocument, parentNode: null });
	}

	remove() {
		this.parentNode?.removeChild(this);
	}
}

export class FakeElement extends FakeText {
	constructor(localName, ownerDocument, namespaceURI) {
		super('', ownerDocument);
		Object.assign(this, { nodeType: 1, localName, namespaceURI, attributes: new Map(), childNodes: [], style: {} });
		this.calls = [];
	}

	setAttribute(name, value) {
		this.attributes.set(name, value);
	}

	removeAttribute(name) {
		this.attributes.delete(name);
	}

	removeChild(child) {
		this.childNodes.splice(this.childNodes.indexOf(child), 1);
		child.parentNode = null;
	}

	insertBefore(child, before) {
		child.parentNode?.removeChild(child);
		const at = before ? this.childNodes.indexOf(before) : this.childNodes.length;
		this.childNodes.splice(at, 0, child);
		child.parentNode = this;
		return child;
	}

	contains(node) {
		return node === this || this.childNodes.some((child) => child.contains?.(node));
	}

	closest(name) {
		return this.localName === name ? this : (this.parentNode?.closest(name) ?? null);
	}

	querySelector(name) {
		return this.childNodes.find((c) => c.localName === name) ?? null;
	}

	scrollIntoView() {
		this.calls.push('scroll');
	}

	focus() {
		this.calls.push('focus');
	}
}

export class FakeDocument {
	constructor() {
		this.body = this.createElement('body');
	}

	createElement(name) {
		return new FakeElement(name, this, 'http://www.w3.org/1999/xhtml');
	}

	createElementNS(namespace, name) {
		return new FakeElement(name, this, namespace);
	}

	createTextNode(data) {
		return new FakeText(data, this);
	}

	getElementById(id, from = this.body) {
		if (from.attributes?.get('id') === id) return from;
		return (from.childNodes ?? []).reduce((found, child) => found ?? this.getElementById(id, child), null);
	}
}

/** Every node of a view, depth first. */
export function walk(node) {
	if (typeof node === 'string') return [node];
	if (Array.isArray(node)) return node.flatMap(walk);
	return node ? [node, ...node.children.flatMap(walk)] : [];
}

export const textOf = (node) => walk(node).filter((n) => typeof n === 'string').join(' ');

export const byId = (view, id) => walk(view).find((n) => n.attrs?.id === id);
