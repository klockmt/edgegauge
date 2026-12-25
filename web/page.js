// Placeholder until the page is built: the machine's name and state.
(function () {
	'use strict';

	const line = document.getElementById('state');

	fetch('api/v1/status')
		.then(function (response) {
			if (!response.ok) throw new Error(String(response.status));
			return response.json();
		})
		.then(function (status) {
			line.textContent = (status.machine.name || 'This machine') + ': ' + status.state;
		})
		.catch(function () {
			line.textContent = 'No answer from the agent.';
		});
})();
