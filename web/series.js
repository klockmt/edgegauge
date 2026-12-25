// Which series of the history the page charts, and how to ask for them.

/** `max_series` of the API. */
export const MAX_SERIES = 16;

const FIXED = [
	'cpu.usage_pct',
	'cpu.temperature_c',
	'memory.used_bytes',
	'network.rx_bytes_per_s',
	'network.tx_bytes_per_s',
];

// The agent refuses a whole query over one id it cannot read, so such a mount is not asked for.
const askable = (subject) => {
	const bytes = new TextEncoder().encode(String(subject)).length;
	return bytes >= 1 && bytes <= 255 && !/\p{Cc}/u.test(subject);
};

/** What a disk reads and what it writes. */
export const diskSeries = (mount) => ['read', 'write'].map((way) => `disks.${way}_bytes_per_s:${mount}`);

/**
 * The disks with a block of their own, each with its place in the list: the one of the system, and
 * any other only while it asks for attention.
 * @example shownDisks({ disks: [{ mount: '/' }, { mount: '/boot' }], problems: [] }).length // 1
 */
export function shownDisks(status) {
	const disks = (status.disks ?? []).map((disk, at) => ({ disk, at }));
	const main = disks.find(({ disk }) => disk.mount === '/') ?? disks[0];
	const asks = (mount) => (status.problems ?? []).some((p) => p.section === 'disks' && p.subject === mount);
	return disks.filter((d) => d === main || asks(d.disk.mount));
}

/**
 * The series of the charts this machine has.
 * @example wantedSeries({ disks: [{ mount: '/' }] }).at(-1) // 'disks.write_bytes_per_s:/'
 */
export function wantedSeries(status) {
	const mounts = shownDisks(status).map(({ disk }) => disk.mount).filter(askable);
	return FIXED.concat(mounts.flatMap(diskSeries));
}

/** One URL for each 16 series. */
export function historyUrls(period, ids) {
	const urls = [];
	for (let at = 0; at < ids.length; at += MAX_SERIES) {
		const query = new URLSearchParams({ period });
		ids.slice(at, at + MAX_SERIES).forEach((id) => query.append('series', id));
		urls.push(`api/v1/history?${query}`);
	}
	return urls;
}
