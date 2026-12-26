import type { Messages } from '$lib/i18n/index.svelte';

export type SectionId =
	| 'basic'
	| 'playback'
	| 'notifications'
	| 'automation'
	| 'storage'
	| 'system'
	| 'account'
	| 'api'
	| 'users';

export interface NavSection {
	id: SectionId;
	label: string;
	keywords: string[];
}

export const SETTINGS_SECTION_IDS: readonly SectionId[] = [
	'basic',
	'playback',
	'notifications',
	'automation',
	'storage',
	'system',
	'account',
	'api',
	'users'
];

const LEGACY_SECTION_ALIASES: Record<string, SectionId> = {
	general: 'basic',
	delivery: 'notifications',
	data: 'storage',
	about: 'system'
};

export function buildSettingsSections(t: Messages, signedIn: boolean, isAdmin = false): NavSection[] {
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
			id: 'notifications',
			label: t.settings.groupNotifications,
			keywords: [t.notifications.title, t.notifications.preferences, t.notifications.history]
		}
	];
	if (isAdmin) {
		list.push({
			id: 'automation',
			label: t.settings.groupAutomation,
			keywords: [
				t.settings.sectionAutomation,
				t.settings.maintenance,
				t.settings.webhookEnabled,
				t.settings.webhookUrl,
				t.settings.transcription,
				t.settings.embeddingTitle,
				t.settings.ragTitle,
				t.settings.refreshInterval,
				t.settings.autoCleanupDays,
				t.settings.keepLatest,
				t.settings.deleteAfterPlayed,
				t.settings.excludeKeywords,
				t.settings.downloadFilenameTemplate
			]
		});
	}
	if (signedIn) {
		list.push({
			id: 'storage',
			label: t.settings.groupStorage,
			keywords: [
				t.settings.sectionStorage,
				t.settings.storage,
				t.settings.opml,
				t.settings.downloadedFeed,
				t.settings.sqliteBackup
			]
		});
	}
	list.push({
		id: 'system',
		label: t.settings.groupSystem,
		keywords: [t.settings.sectionAbout, t.diagnostics.title, t.settings.website, t.settings.sourceCode]
	});
	if (signedIn) {
		list.push(
			{
				id: 'account',
				label: t.settings.groupAccount,
				keywords: [
					t.settings.sectionAccount,
					t.settings.changePassword,
					t.settings.mfa,
					t.settings.passkeysTitle,
					t.settings.profileIcon
				]
			},
			{
				id: 'api',
				label: t.settings.groupApi,
				keywords: [
					t.settings.apiKeys,
					t.settings.apiMcp,
					t.settings.pairMobile,
					t.settings.createKey,
					t.settings.keyNamePlaceholder,
					t.settings.noKeys
				]
			}
		);
	}
	if (signedIn && isAdmin) {
		list.push({
			id: 'users',
			label: t.settings.groupUsers,
			keywords: [
				t.settings.invitesUsers,
				t.settings.createInvite,
				t.settings.role,
				t.settings.disabled,
				t.settings.enable,
				t.settings.disable
			]
		});
	}
	return list;
}

export function isSectionId(value: string): value is SectionId {
	return (SETTINGS_SECTION_IDS as readonly string[]).includes(value);
}

export function resolveSectionParam(
	requested: string | null,
	signedIn: boolean,
	isAdmin = true
): SectionId | null {
	if (!requested) return null;
	const mapped = LEGACY_SECTION_ALIASES[requested] ?? requested;
	if (!isSectionId(mapped)) return null;
	if (!signedIn && (mapped === 'storage' || mapped === 'account' || mapped === 'api' || mapped === 'users'))
		return null;
	if (!isAdmin && (mapped === 'automation' || mapped === 'users')) return null;
	return mapped;
}
