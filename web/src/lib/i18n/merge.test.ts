import { describe, expect, it } from 'vitest';
import type { LocaleMessages } from './messages/en';
import { en } from './messages/en';
import { mergeMessages } from './merge';

describe('mergeMessages', () => {
	it('prefers translated strings and falls back for missing keys', () => {
		const merged = mergeMessages(en, { settings: { title: 'Einstellungen' } });

		expect(merged.settings.title).toBe('Einstellungen');
		expect(merged.settings.subtitle).toBe(en.settings.subtitle);
	});

	it('merges nested namespaces and ignores unknown override keys', () => {
		const overrides = {
			settings: {
				featureStatus: '機能ステータス',
				extraUnknownKey: 'ignored'
			},
			unexpectedNamespace: { title: 'ignored' }
		} as unknown as LocaleMessages;
		const merged = mergeMessages(en, overrides);

		expect(merged.settings.featureStatus).toBe('機能ステータス');
		expect(merged.settings.title).toBe(en.settings.title);
		expect('unexpectedNamespace' in merged).toBe(false);
	});
});
