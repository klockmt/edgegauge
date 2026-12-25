// Which language, and a text from the table in it.
import { TEXTS } from './texts.js';

/**
 * The first of the browser's languages that the page speaks, English otherwise.
 * @example pickLanguage(['fr-FR', 'pt-PT']) // 'pt-BR'
 */
export function pickLanguage(languages) {
	for (const tag of languages ?? []) {
		const primary = String(tag).toLowerCase().split('-')[0];
		if (primary === 'pt') return 'pt-BR';
		if (primary === 'en') return 'en';
	}
	return 'en';
}

function fill(text, params) {
	return text.replace(/\{(\w+)\}/g, (whole, name) => (name in params ? String(params[name]) : whole));
}

/**
 * The texts of one language. `localized` picks a plugin's own `{en, 'pt-BR'}` text.
 * @example createWords('en').t('problemCount', { n: 2 }) // '2 problems'
 */
export function createWords(language) {
	const table = TEXTS[language] ?? TEXTS.en;
	const plurals = new Intl.PluralRules(language);
	const t = (key, params = {}) => {
		const entry = table[key];
		if (entry === undefined) return key;
		const text = typeof entry === 'string' ? entry : (entry[plurals.select(params.n)] ?? entry.other);
		return fill(text, params);
	};
	const localized = (value) => value?.[language] ?? value?.en ?? '';
	return { language, t, localized };
}
