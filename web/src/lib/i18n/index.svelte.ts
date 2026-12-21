import { en, type Messages } from './messages/en';
import { ja } from './messages/ja';

export type Locale = 'ja' | 'en';

export const LOCALES: readonly { code: Locale; label: string }[] = [
	{ code: 'ja', label: '日本語' },
	{ code: 'en', label: 'English' }
];

const STORAGE_KEY = 'mion-locale';
const DICTIONARIES: Record<Locale, Messages> = { ja, en };

function detectInitialLocale(): Locale {
	if (typeof window === 'undefined') return 'ja';
	try {
		const saved = localStorage.getItem(STORAGE_KEY);
		if (saved === 'ja' || saved === 'en') return saved;
	} catch {
		// ignore storage errors
	}
	return navigator.language.toLowerCase().startsWith('ja') ? 'ja' : 'en';
}

export const i18n = $state<{ locale: Locale }>({
	locale: detectInitialLocale()
});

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
