// The tree of disks and partitions: asked for only while its fold is open, as it can be long.

const REFRESH_MS = 60000;
const RETRY_MS = 10000;

function readDevices(body) {
	if (body?.schema !== 'edgegauge.block-devices/v1') {
		throw new Error(`block devices with schema ${JSON.stringify(body?.schema)}: expected edgegauge.block-devices/v1`);
	}
	return body.devices;
}

class Partitions {
	/** `state` is `loading`, `ok` or `failed`; `devices` is null where the machine has no such list. */
	held = { state: 'loading', devices: null };
	nextAt = 0;
	busy = false;

	constructor({ fetchJson, now }) {
		Object.assign(this, { fetchJson, now });
	}

	/** Asks when it is time to: null, or a promise that ends when the answer is held. */
	refresh() {
		if (this.busy || this.now() < this.nextAt) return null;
		this.busy = true;
		return this.load();
	}

	async load() {
		try {
			this.held = { state: 'ok', devices: readDevices(await this.fetchJson('api/v1/block-devices')) };
			this.nextAt = this.now() + REFRESH_MS;
		} catch {
			// What was read before stays: the list hardly ever changes.
			if (this.held.state !== 'ok') this.held = { state: 'failed', devices: null };
			this.nextAt = this.now() + RETRY_MS;
		}
		this.busy = false;
	}
}

/**
 * `fetchJson(url)` answers the body or throws, `now()` is in ms.
 * @example createPartitions({ fetchJson, now: Date.now }).refresh()
 */
export const createPartitions = (ports) => new Partitions(ports);

/**
 * The devices in the order they are listed, each with the lines that `lsblk` draws before its name.
 * @example branches([{ name: 'sda', children: [{ name: 'sda1', children: [] }] }])[1].lead // '└─'
 */
export function branches(devices, before = null) {
	return devices.flatMap((device, at) => {
		const last = at === devices.length - 1;
		const lead = before === null ? '' : before + (last ? '└─' : '├─');
		const below = before === null ? '' : before + (last ? '  ' : '│ ');
		return [{ ...device, lead }, ...branches(device.children, below)];
	});
}
