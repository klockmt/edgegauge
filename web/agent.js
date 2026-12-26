// What comes from the agent: a failed or strange answer is an error, never figures.

async function answerTo(url, signal, fetcher) {
	const response = await fetcher(url, { signal, cache: 'no-store' });
	if (!response.ok) {
		throw Object.assign(new Error(`${url}: HTTP ${response.status}, expected 200`), { status: response.status });
	}
	return response;
}

export async function fetchJson(url, signal, fetcher = fetch) {
	return (await answerTo(url, signal, fetcher)).json();
}

/** The status, and how old it is: a hub gives the last one of a machine that does not answer. */
export async function fetchStatus(url, signal, fetcher = fetch) {
	const response = await answerTo(url, signal, fetcher);
	return { status: readStatus(await response.json()), ageS: Number(response.headers.get('age') ?? 0) };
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
