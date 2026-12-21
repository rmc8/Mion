export type Locale =
	| 'ja'
	| 'en'
	| 'de'
	| 'zh-Hans'
	| 'zh-Hant'
	| 'fr'
	| 'es'
	| 'ko'
	| 'pt-BR'
	| 'it'
	| 'ru'
	| 'nl'
	| 'pl'
	| 'tr'
	| 'vi'
	| 'id'
	| 'th'
	| 'hi'
	| 'uk'
	| 'ar';

export const LOCALES: readonly { code: Locale; label: string }[] = [
	{ code: 'ja', label: '日本語' },
	{ code: 'en', label: 'English' },
	{ code: 'de', label: 'Deutsch' },
	{ code: 'zh-Hans', label: '简体中文' },
	{ code: 'zh-Hant', label: '繁體中文' },
	{ code: 'fr', label: 'Français' },
	{ code: 'es', label: 'Español' },
	{ code: 'ko', label: '한국어' },
	{ code: 'pt-BR', label: 'Português (BR)' },
	{ code: 'it', label: 'Italiano' },
	{ code: 'ru', label: 'Русский' },
	{ code: 'nl', label: 'Nederlands' },
	{ code: 'pl', label: 'Polski' },
	{ code: 'tr', label: 'Türkçe' },
	{ code: 'vi', label: 'Tiếng Việt' },
	{ code: 'id', label: 'Bahasa Indonesia' },
	{ code: 'th', label: 'ไทย' },
	{ code: 'hi', label: 'हिन्दी' },
	{ code: 'uk', label: 'Українська' },
	{ code: 'ar', label: 'العربية' }
];

export const RTL_LOCALES: ReadonlySet<Locale> = new Set(['ar']);

const BASE_LOCALE_MAP: Readonly<Record<string, Locale>> = {
	ja: 'ja',
	en: 'en',
	de: 'de',
	fr: 'fr',
	es: 'es',
	ko: 'ko',
	it: 'it',
	ru: 'ru',
	nl: 'nl',
	pl: 'pl',
	tr: 'tr',
	vi: 'vi',
	id: 'id',
	th: 'th',
	hi: 'hi',
	uk: 'uk',
	ar: 'ar',
	pt: 'pt-BR',
	zh: 'zh-Hans'
};

/** Maps a BCP 47 language tag to a supported locale, or `null` when unsupported. */
export function matchLocale(tag: string): Locale | null {
	const normalized = tag.trim().toLowerCase().replace(/_/g, '-');
	if (!normalized) return null;
	if (
		normalized === 'zh-tw' ||
		normalized === 'zh-hk' ||
		normalized === 'zh-mo' ||
		normalized.startsWith('zh-hant')
	) {
		return 'zh-Hant';
	}
	if (normalized.startsWith('zh-hans')) return 'zh-Hans';
	const base = normalized.split('-')[0] ?? '';
	return BASE_LOCALE_MAP[base] ?? null;
}

/** Picks the first supported locale from the browser's ordered language preferences. */
export function resolveBrowserLocale(languages: readonly string[]): Locale {
	for (const tag of languages) {
		const matched = matchLocale(tag);
		if (matched) return matched;
	}
	return 'en';
}
