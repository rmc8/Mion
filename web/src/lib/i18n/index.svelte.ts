import { en, type Messages } from './messages/en';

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

const STORAGE_KEY = 'mion-locale';

const LOADERS: Record<Locale, () => Promise<Messages>> = {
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
	if (typeof window === 'undefined') return 'ja';
	try {
		const saved = localStorage.getItem(STORAGE_KEY);
		if (isLocale(saved)) return saved;
	} catch {
		// ignore storage errors
	}
	const nav = navigator.language.toLowerCase();
	if (nav.startsWith('ja')) return 'ja';
	if (nav.startsWith('de')) return 'de';
	if (nav.startsWith('zh-tw') || nav.startsWith('zh-hk') || nav.startsWith('zh-mo') || nav.startsWith('zh-hant')) {
		return 'zh-Hant';
	}
	if (nav.startsWith('zh')) return 'zh-Hans';
	if (nav.startsWith('fr')) return 'fr';
	if (nav.startsWith('es')) return 'es';
	if (nav.startsWith('ko')) return 'ko';
	if (nav.startsWith('pt')) return 'pt-BR';
	if (nav.startsWith('it')) return 'it';
	if (nav.startsWith('ru')) return 'ru';
	if (nav.startsWith('nl')) return 'nl';
	if (nav.startsWith('pl')) return 'pl';
	if (nav.startsWith('tr')) return 'tr';
	if (nav.startsWith('vi')) return 'vi';
	if (nav.startsWith('id')) return 'id';
	if (nav.startsWith('th')) return 'th';
	if (nav.startsWith('hi')) return 'hi';
	if (nav.startsWith('uk')) return 'uk';
	if (nav.startsWith('ar')) return 'ar';
	return 'en';
}

const RTL_LOCALES: ReadonlySet<Locale> = new Set(['ar']);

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
				loaded[locale] = dictionary;
			})
			.finally(() => {
				pending.delete(locale);
			});
		pending.set(locale, promise);
	}
	await promise;
}

export async function setLocale(next: Locale) {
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
