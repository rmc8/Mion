import { en, type LocaleMessages, type Messages } from './messages/en';

import { LOCALES, RTL_LOCALES, resolveBrowserLocale, type Locale } from './locale';
import { mergeMessages } from './merge';

export { LOCALES, type Locale };
export type { Messages };

const STORAGE_KEY = 'mion-locale';

const LOADERS: Record<Locale, () => Promise<LocaleMessages>> = {
	en: async () => en,
	ja: async () => (await import('./messages/ja')).ja,
	de: async () => (await import('./messages/de')).de,
	'zh-Hans': async () => (await import('./messages/zh-Hans')).zhHans,
	'zh-Hant': async () => (await import('./messages/zh-Hant')).zhHant,
	fr: async () => (await import('./messages/fr')).fr,
	es: async () => (await import('./messages/es')).es,
	ko: async () => (await import('./messages/ko')).ko,
	'pt-BR': async () => (await import('./messages/pt-BR')).ptBR,
	it: async () => (await import('./messages/it')).it,
	ru: async () => (await import('./messages/ru')).ru,
	nl: async () => (await import('./messages/nl')).nl,
	pl: async () => (await import('./messages/pl')).pl,
	tr: async () => (await import('./messages/tr')).tr,
	vi: async () => (await import('./messages/vi')).vi,
	id: async () => (await import('./messages/id')).id,
	th: async () => (await import('./messages/th')).th,
	hi: async () => (await import('./messages/hi')).hi,
	uk: async () => (await import('./messages/uk')).uk,
	ar: async () => (await import('./messages/ar')).ar
};

const loaded = $state<Partial<Record<Locale, Messages>>>({ en });
const pending = new Map<Locale, Promise<void>>();
let localeRequest = 0;

function isLocale(value: string | null): value is Locale {
	return value !== null && Object.prototype.hasOwnProperty.call(LOADERS, value);
}

function detectInitialLocale(): Locale {
	try {
		const saved = localStorage.getItem(STORAGE_KEY);
		if (isLocale(saved)) return saved;
	} catch {
		// ignore storage errors
	}
	const languages =
		navigator.languages && navigator.languages.length > 0
			? navigator.languages
			: navigator.language
				? [navigator.language]
				: [];
	return resolveBrowserLocale(languages);
}

function applyDocumentLocale(locale: Locale) {
	if (typeof document === 'undefined') return;
	document.documentElement.lang = locale;
	document.documentElement.dir = RTL_LOCALES.has(locale) ? 'rtl' : 'ltr';
}

export const i18n = $state<{ locale: Locale }>({
	locale: detectInitialLocale()
});

if (typeof document !== 'undefined') {
	applyDocumentLocale(i18n.locale);
}

export async function ensureLocale(locale: Locale): Promise<void> {
	if (loaded[locale]) return;
	let promise = pending.get(locale);
	if (!promise) {
		promise = LOADERS[locale]()
			.then((dictionary) => {
				loaded[locale] = mergeMessages(en, dictionary);
			})
			.finally(() => {
				pending.delete(locale);
			});
		pending.set(locale, promise);
	}
	await promise;
}

export async function setLocale(next: Locale): Promise<void> {
	if (!isLocale(next)) return;
	const request = ++localeRequest;
	try {
		await ensureLocale(next);
	} catch {
		return;
	}
	if (request !== localeRequest) return;
	i18n.locale = next;
	if (typeof document !== 'undefined') {
		applyDocumentLocale(next);
	}
	try {
		localStorage.setItem(STORAGE_KEY, next);
	} catch {
		// ignore storage errors
	}
}

export function messages(): Messages {
	return loaded[i18n.locale] ?? en;
}

export function translateError(code?: string): string {
	const dict = messages().errors;
	if (code && code in dict) {
		return dict[code as keyof typeof dict];
	}
	return dict.NETWORK_ERROR;
}
