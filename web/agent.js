// What comes from the agent: a failed or strange answer is an error, never figures.

export async function fetchJson(url, signal, fetcher = fetch) {
	const response = await fetcher(url, { signal, cache: 'no-store' });
	if (!response.ok) {
		throw Object.assign(new Error(`${url}: HTTP ${response.status}, expected 200`), { status: response.status });
	}
	return response.json();
}

const isObject = (value) => typeof value === 'object' && value !== null && !Array.isArray(value);

/** The parts every view reads are there, so that no view has to doubt them. */
export function readStatus(body) {
	const known =
		isObject(body) &&
		body.schema === 'edgegauge.status/v1' &&
		[body.machine, body.cpu, body.memory].every(isObject) &&
		[body.problems, body.plugins].every(Array.isArray);
	if (!known) throw new Error(`status with schema ${JSON.stringify(body?.schema)}: expected edgegauge.status/v1`);
	return body;
}
