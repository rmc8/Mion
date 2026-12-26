import { describe, expect, it } from 'vitest';
import { en, type Messages } from '../../lib/i18n/messages/en';
import { buildSettingsSections, resolveSectionParam } from './settings-sections';

const messages = en as unknown as Messages;

describe('resolveSectionParam', () => {
	it('maps legacy section ids to their current sections', () => {
		expect(resolveSectionParam('general', true, true)).toBe('basic');
		expect(resolveSectionParam('delivery', true, true)).toBe('notifications');
		expect(resolveSectionParam('data', true, true)).toBe('storage');
		expect(resolveSectionParam('about', true, true)).toBe('system');
	});

	it('accepts current ids and rejects unknown values', () => {
		expect(resolveSectionParam('playback', true, true)).toBe('playback');
		expect(resolveSectionParam('api', true, true)).toBe('api');
		expect(resolveSectionParam('storage', true, false)).toBe('storage');
		expect(resolveSectionParam('storage', false, true)).toBeNull();
		expect(resolveSectionParam('nope', true, true)).toBeNull();
		expect(resolveSectionParam(null, true, true)).toBeNull();
	});

	it('hides signed-in and admin sections from users without access', () => {
		expect(resolveSectionParam('users', false, true)).toBeNull();
		expect(resolveSectionParam('account', false, true)).toBeNull();
		expect(resolveSectionParam('api', false, true)).toBeNull();
		expect(resolveSectionParam('users', true, false)).toBeNull();
		expect(resolveSectionParam('automation', true, false)).toBeNull();
	});
});

describe('buildSettingsSections', () => {
	it('orders sections for signed-in admins', () => {
		const sections = buildSettingsSections(messages, true, true);
		expect(sections.map((section) => section.id)).toEqual([
			'basic',
			'playback',
			'notifications',
			'automation',
			'storage',
			'system',
			'account',
			'api',
			'users'
		]);
		expect(sections.every((section) => section.keywords.length > 0)).toBe(true);
	});

	it('omits signed-in and admin sections when signed out', () => {
		const sections = buildSettingsSections(messages, false, false);
		expect(sections.map((section) => section.id)).toEqual([
			'basic',
			'playback',
			'notifications',
			'system'
		]);
	});

	it('keeps API separate from user management', () => {
		const sections = buildSettingsSections(messages, true, true);
		const api = sections.find((section) => section.id === 'api');
		const users = sections.find((section) => section.id === 'users');
		expect(api?.keywords).toContain(messages.settings.apiKeys);
		expect(users?.keywords).not.toContain(messages.settings.apiKeys);
	});
});
