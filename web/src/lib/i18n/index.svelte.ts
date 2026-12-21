import { en, type Messages } from './messages/en';
import { ja } from './messages/ja';
import { de } from './messages/de';
import { zhHans } from './messages/zh-Hans';
import { fr } from './messages/fr';
import { es } from './messages/es';
import { ko } from './messages/ko';
import { ptBR } from './messages/pt-BR';
import { zhHant } from './messages/zh-Hant';
import { it } from './messages/it';
import { ru } from './messages/ru';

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
	| 'ru';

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
	{ code: 'ru', label: 'Русский' }
];

const STORAGE_KEY = 'mion-locale';
const DICTIONARIES: Record<Locale, Messages> = {
	ja,
	en,
	de,
	'zh-Hans': zhHans,
	'zh-Hant': zhHant,
	fr,
	es,
	ko,
	'pt-BR': ptBR,
	it,
	ru
};

function isLocale(value: string | null): value is Locale {
	return value !== null && value in DICTIONARIES;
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
	return 'en';
}

export const i18n = $state<{ locale: Locale }>({
	locale: detectInitialLocale()
});

if (typeof document !== 'undefined') {
	document.documentElement.lang = i18n.locale;
}

export function setLocale(next: Locale) {
	i18n.locale = next;
	if (typeof document !== 'undefined') {
		document.documentElement.lang = next;
	}
	try {
		localStorage.setItem(STORAGE_KEY, next);
	} catch {
		// ignore storage errors
	}
}

export function messages(): Messages {
	return DICTIONARIES[i18n.locale];
}

export function translateError(code?: string): string {
	const dict = messages().errors;
	if (code && code in dict) {
		return dict[code as keyof typeof dict];
	}
	return dict.NETWORK_ERROR;
}
