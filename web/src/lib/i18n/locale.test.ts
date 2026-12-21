import { describe, expect, it } from 'vitest';
import { matchLocale, resolveBrowserLocale } from './locale';

describe('matchLocale', () => {
	it('matches exact and regional tags', () => {
		expect(matchLocale('ja-JP')).toBe('ja');
		expect(matchLocale('en-GB')).toBe('en');
		expect(matchLocale('pt-PT')).toBe('pt-BR');
		expect(matchLocale('es-419')).toBe('es');
		expect(matchLocale('de_DE')).toBe('de');
		expect(matchLocale('zh-CN')).toBe('zh-Hans');
		expect(matchLocale('zh-Hans-SG')).toBe('zh-Hans');
		expect(matchLocale('zh-TW')).toBe('zh-Hant');
		expect(matchLocale('zh-HK')).toBe('zh-Hant');
		expect(matchLocale('zh-Hant-TW')).toBe('zh-Hant');
	});

	it('returns null for unsupported or empty tags', () => {
		expect(matchLocale('sv-SE')).toBeNull();
		expect(matchLocale('')).toBeNull();
	});
});

describe('resolveBrowserLocale', () => {
	it('uses the first supported browser language', () => {
		expect(resolveBrowserLocale(['ja-JP', 'en-US'])).toBe('ja');
		expect(resolveBrowserLocale(['sv-SE', 'fr-FR', 'en-US'])).toBe('fr');
	});

	it('falls back to English when nothing matches', () => {
		expect(resolveBrowserLocale([])).toBe('en');
		expect(resolveBrowserLocale(['sv-SE', 'fi-FI'])).toBe('en');
	});
});
