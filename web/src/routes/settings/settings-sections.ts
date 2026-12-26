import type { Messages } from '$lib/i18n/index.svelte';

export type SectionId = 'basic' | 'playback' | 'delivery' | 'system' | 'users';

export interface NavSection {
	id: SectionId;
	label: string;
	keywords: string[];
}

export const SETTINGS_SECTION_IDS: readonly SectionId[] = [
	'basic',
	'playback',
	'delivery',
	'system',
	'users'
];

const LEGACY_SECTION_ALIASES: Record<string, SectionId> = {
	general: 'basic',
	account: 'users',
	automation: 'delivery',
	data: 'system',
	about: 'system'
};

export function buildSettingsSections(t: Messages, signedIn: boolean): NavSection[] {
	const list: NavSection[] = [
		{
			id: 'basic',
			label: t.settings.groupBasic,
			keywords: [
				t.settings.sectionGeneral,
				t.settings.appearance,
				t.settings.accent,
				t.settings.density,
				t.settings.fontFamily,
				t.settings.cornerRadius,
				t.settings.fontScale,
				t.settings.themePresets,
				t.settings.language,
				t.settings.toggleTheme
			]
		},
		{
			id: 'playback',
			label: t.settings.groupPlayback,
			keywords: [
				t.settings.sectionPlayback,
				t.settings.playbackSpeed,
				t.settings.audioQuality,
				t.settings.skipBackForward,
				t.settings.autoCompleteRemaining,
				t.settings.defaultSkipIntroOutro,
				t.settings.skipAds,
				t.settings.autoPlayNext,
				t.player.voiceBoost,
				t.queue.remaining
			]
		},
		{
			id: 'delivery',
			label: t.settings.groupDelivery,
			keywords: [
				t.notifications.title,
				t.settings.sectionAutomation,
				t.settings.webhookEnabled,
				t.settings.webhookUrl,
				t.settings.transcription,
				t.settings.embeddingTitle,
				t.settings.ragTitle,
				t.settings.maintenance,
				t.settings.refreshInterval,
				t.settings.autoCleanupDays,
				t.settings.keepLatest,
				t.settings.deleteAfterPlayed
			]
		},
		{
			id: 'system',
			label: t.settings.groupSystem,
			keywords: [
				t.settings.sectionStorage,
				t.settings.storage,
				t.settings.opml,
				t.settings.downloadedFeed,
				t.settings.sqliteBackup,
				t.settings.sectionAbout,
				t.diagnostics.title
			]
		}
	];
	if (signedIn) {
		list.push({
			id: 'users',
			label: t.settings.groupUsers,
			keywords: [
				t.settings.sectionAccount,
				t.settings.changePassword,
				t.settings.mfa,
				t.settings.apiKeys,
				t.settings.invitesUsers,
				t.settings.profileIcon
			]
		});
	}
	return list;
}

export function resolveSectionParam(requested: string | null, signedIn: boolean): SectionId | null {
	if (!requested) return null;
	const mapped = LEGACY_SECTION_ALIASES[requested] ?? requested;
	if (!SETTINGS_SECTION_IDS.includes(mapped as SectionId)) return null;
	if (mapped === 'users' && !signedIn) return null;
	return mapped as SectionId;
}
