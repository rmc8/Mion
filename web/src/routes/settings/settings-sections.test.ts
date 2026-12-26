import { describe, expect, it } from 'vitest';
import { en, type Messages } from '../../lib/i18n/messages/en';
import { buildSettingsSections, resolveSectionParam } from './settings-sections';

const messages = en as unknown as Messages;

describe('resolveSectionParam', () => {
	it('maps legacy section ids to their new groups', () => {
		expect(resolveSectionParam('general', true)).toBe('basic');
		expect(resolveSectionParam('account', true)).toBe('users');
		expect(resolveSectionParam('automation', true)).toBe('delivery');
		expect(resolveSectionParam('data', true)).toBe('system');
		expect(resolveSectionParam('about', true)).toBe('system');
	});

	it('accepts current ids and rejects unknown values', () => {
		expect(resolveSectionParam('playback', true)).toBe('playback');
		expect(resolveSectionParam('delivery', false)).toBe('delivery');
		expect(resolveSectionParam('nope', true)).toBeNull();
		expect(resolveSectionParam(null, true)).toBeNull();
	});

	it('hides the user management group when signed out', () => {
		expect(resolveSectionParam('users', false)).toBeNull();
		expect(resolveSectionParam('account', false)).toBeNull();
	});
});

describe('buildSettingsSections', () => {
	it('orders the five groups for signed-in users', () => {
		const sections = buildSettingsSections(messages, true);
		expect(sections.map((section) => section.id)).toEqual([
			'basic',
			'playback',
			'delivery',
			'system',
			'users'
		]);
		expect(sections.every((section) => section.keywords.length > 0)).toBe(true);
	});

	it('omits user management when signed out', () => {
		const sections = buildSettingsSections(messages, false);
		expect(sections.map((section) => section.id)).not.toContain('users');
	});
});
