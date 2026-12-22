<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { toast } from 'svelte-sonner';
	import * as Select from '$lib/components/ui/select';
	import * as ToggleGroup from '$lib/components/ui/toggle-group';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { Switch } from '$lib/components/ui/switch';
	import { i18n, LOCALES, messages, setLocale, translateError, type Locale } from '$lib/i18n/index.svelte';
	import {
		applyAccent,
		applyCustomAccent,
		applyDensity,
		applyFont,
		applyRadius,
		applyScale,
		applyTheme,
		applyThemePreset,
		deleteThemePreset,
		saveThemePreset,
		THEME_ACCENTS,
		THEME_DENSITIES,
		THEME_FONTS,
		THEME_RADII,
		THEME_SCALES,
		themePresets,
		themeState,
		type ThemeAccent,
		type ThemeDensity,
		type ThemeFont,
		type ThemeMode,
		type ThemeRadius,
		type ThemeScale
	} from '$lib/theme.svelte';
	import {
		player,
		setAutoCompleteRemaining,
		setDefaultSkipIntroOutro,
		setSkipSeconds,
		setSpeed,
		toggleAutoPlay,
		toggleShowRemaining,
		toggleSkipAds,
		toggleVoiceBoost
	} from '$lib/stores/player.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		SESSION_TOKEN,
		setAuthToken,
		usesApiKeyHeader,
		type ApiKeyInfo,
		type DownloadJob,
		type SemanticStatus,
		type StorageUsage,
		type User
	} from '$lib/api/client.svelte';
	import { formatBytes } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import { Slider } from '$lib/components/ui/slider';
	import CheckIcon from '@lucide/svelte/icons/check';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import LogOutIcon from '@lucide/svelte/icons/log-out';
	import ExternalLinkIcon from '@lucide/svelte/icons/external-link';

	type SectionId = 'general' | 'playback' | 'account' | 'automation' | 'data' | 'about';

	interface ServerSettings {
		refresh_interval_minutes: number;
		auto_cleanup_days: number;
		keep_latest_per_podcast: number;
		delete_after_played: boolean;
		exclude_keywords: string;
		download_filename_template: string;
		webhook_enabled: boolean;
		webhook_url: string;
		webhook_events: string[];
		transcription_provider: string;
		transcription_api_key: string;
		transcription_api_key_set: boolean;
		transcription_base_url: string;
		transcription_model: string;
		transcription_language: string;
		transcription_local_binary: string;
		transcription_local_model: string;
		embedding_provider: string;
		embedding_api_key: string;
		embedding_api_key_set: boolean;
		embedding_base_url: string;
		embedding_model: string;
		rag_provider: string;
		rag_api_key: string;
		rag_api_key_set: boolean;
		rag_base_url: string;
		rag_model: string;
	}

	interface SystemInfo {
		version: string;
		os: string;
		arch: string;
		db_bytes: number;
		db_available: boolean;
		media_bytes: number;
		downloaded_files: number;
		podcast_count: number;
		failed_feeds: number;
		episode_count: number;
		user_count: number;
	}

	interface ManagedUser {
		id: number;
		name: string;
		email: string;
		role: string;
		disabled: boolean;
	}

	const t = $derived(messages());
	function avatarSrc(value?: string | null): string | null {
		return value ? (value.startsWith('/') ? withBase(value) : value) : null;
	}
	const isAdmin = $derived(authStore.user?.role === 'admin');
	const skipChoices = [10, 15, 30, 45, 60];
	const completeChoices = [0, 15, 30, 60];
	const themes: { mode: ThemeMode; label: string }[] = $derived([
		{ mode: 'light', label: t.settings.themeLight },
		{ mode: 'dark', label: t.settings.themeDark },
		{ mode: 'system', label: t.settings.themeSystem }
	]);
	const accentLabels: Record<ThemeAccent, string> = $derived({
		neutral: t.settings.accentNeutral,
		blue: t.settings.accentBlue,
		green: t.settings.accentGreen,
		purple: t.settings.accentPurple,
		orange: t.settings.accentOrange,
		rose: t.settings.accentRose,
		custom: t.settings.accentCustom
	});
	const accentSwatchColors: Record<Exclude<ThemeAccent, 'custom'>, string> = {
		neutral: '#525252',
		blue: '#3b82f6',
		green: '#16a34a',
		purple: '#9333ea',
		orange: '#ea580c',
		rose: '#e11d48'
	};
	const accents = $derived(
		THEME_ACCENTS.map((accent) => ({
			accent,
			label: accentLabels[accent],
			color: accent === 'custom' ? themeState.customColor : accentSwatchColors[accent]
		}))
	);
	const densityLabels: Record<ThemeDensity, string> = $derived({
		comfortable: t.settings.densityComfortable,
		compact: t.settings.densityCompact
	});
	const densities = $derived(THEME_DENSITIES.map((density) => ({ density, label: densityLabels[density] })));
	const fontLabels: Record<ThemeFont, string> = $derived({
		sans: t.settings.fontSans,
		system: t.settings.fontSystem,
		serif: t.settings.fontSerif,
		mono: t.settings.fontMono
	});
	const fonts = $derived(THEME_FONTS.map((font) => ({ font, label: fontLabels[font] })));
	const radiusLabels: Record<ThemeRadius, string> = $derived({
		default: t.settings.radiusDefault,
		rounded: t.settings.radiusRounded,
		square: t.settings.radiusSquare
	});
	const radii = $derived(THEME_RADII.map((radius) => ({ radius, label: radiusLabels[radius] })));
	const scaleLabels: Record<ThemeScale, string> = $derived({
		small: t.settings.scaleSmall,
		default: t.settings.scaleDefault,
		large: t.settings.scaleLarge
	});
	const scales = $derived(THEME_SCALES.map((scale) => ({ scale, label: scaleLabels[scale] })));
	let presetName = $state('');
	const currentLocaleLabel = $derived(
		LOCALES.find((l) => l.code === i18n.locale)?.label ?? i18n.locale
	);

	const sections = $derived.by(() => {
		const list: { id: SectionId; label: string }[] = [
			{ id: 'general', label: t.settings.sectionGeneral },
			{ id: 'playback', label: t.settings.sectionPlayback }
		];
		if (authStore.token) {
			list.push({ id: 'account', label: t.settings.sectionAccount });
			if (isAdmin) {
				list.push({ id: 'automation', label: t.settings.sectionAutomation });
			}
			list.push({ id: 'data', label: t.settings.sectionStorage });
		}
		list.push({ id: 'about', label: t.settings.sectionAbout });
		return list;
	});

	let activeSection = $state<SectionId>('general');
	const currentSectionLabel = $derived(
		sections.find((section) => section.id === activeSection)?.label ?? ''
	);
	let apiKeys = $state<ApiKeyInfo[]>([]);
	let storage = $state<StorageUsage | null>(null);
	let downloadJobs = $state<DownloadJob[]>([]);
	let keyName = $state('');
	let newPlaintextKey = $state<string | null>(null);
	let keyError = $state<string | null>(null);
	let opmlBusy = $state(false);
	let maintenanceBusy = $state(false);
	let opmlInputEl = $state<HTMLInputElement | null>(null);
	let feedBusy = $state(false);
	let feedUrl = $state<string | null>(null);
	let feedError = $state<string | null>(null);
	let mfaEnabled = $state(false);
	let mfaSetupSecret = $state<string | null>(null);
	let mfaCodeInput = $state('');
	let mfaRecoveryCodes = $state<string[] | null>(null);
	let mfaDisablePassword = $state('');
	let mfaBusy = $state(false);
	let mfaError = $state<string | null>(null);
	let avatarBusy = $state(false);
	let avatarInputEl = $state<HTMLInputElement | null>(null);
	let semanticStatus = $state<SemanticStatus | null>(null);
	let semanticBusy = $state(false);

	// Account: password change, invites, users
	let currentPassword = $state('');
	let newPassword = $state('');
	let passwordBusy = $state(false);
	let inviteRole = $state('user');
	const roleOptions = ['admin', 'manager', 'user', 'guest'];
	let inviteCode = $state<string | null>(null);
	let inviteBusy = $state(false);
	let managedUsers = $state<ManagedUser[]>([]);

	// Automation & notifications (admin)
	let serverSettings = $state<ServerSettings>({
		refresh_interval_minutes: 60,
		auto_cleanup_days: 0,
		keep_latest_per_podcast: 0,
		delete_after_played: false,
		exclude_keywords: '',
		download_filename_template: 'ep-{episode_id}',
		webhook_enabled: false,
		webhook_url: '',
		webhook_events: ['new_episode', 'feed_error'],
		transcription_provider: '',
		transcription_api_key: '',
		transcription_api_key_set: false,
		transcription_base_url: '',
		transcription_model: '',
		transcription_language: '',
		transcription_local_binary: '',
		transcription_local_model: '',
		embedding_provider: '',
		embedding_api_key: '',
		embedding_api_key_set: false,
		embedding_base_url: '',
		embedding_model: '',
		rag_provider: '',
		rag_api_key: '',
		rag_api_key_set: false,
		rag_base_url: '',
		rag_model: ''
	});
	let savingServer = $state(false);
	let testingWebhook = $state(false);
	let testingTranscription = $state(false);
	let transcriptionClearKey = $state(false);
	let testingEmbedding = $state(false);
	let embeddingClearKey = $state(false);
	let ragClearKey = $state(false);

	const embeddingProviders = ['openai', 'openai_compatible', 'ollama'];
	let systemInfo = $state<SystemInfo | null>(null);

	const transcriptionProviders = [
		'openai',
		'groq',
		'google',
		'openrouter',
		'bifrost',
		'opencodego',
		'openai_compatible',
		'ollama',
		'deepgram',
		'assemblyai',
		'elevenlabs',
		'mistral',
		'together',
		'fireworks',
		'azure_openai',
		'local'
	];

	const projectLinks = $derived([
		{ label: t.settings.website, href: 'https://mion.rmc-8.com/' },
		{ label: t.settings.sourceCode, href: 'https://github.com/rmc8/Mion' },
		{ label: t.settings.sponsorGithub, href: 'https://github.com/sponsors/rmc8' },
		{ label: t.settings.buyMeACoffee, href: 'https://buymeacoffee.com/rmc8' },
		{ label: t.settings.ofuse, href: 'https://ofuse.me/rmc8' }
	]);

	function isCurrentKey(key: ApiKeyInfo): boolean {
		return Boolean(authStore.token && !key.revoked_at && usesApiKeyHeader(authStore.token) && authStore.token.startsWith(key.key_prefix));
	}

	async function loadAccountData() {
		if (!authStore.token) return;
		try {
			const [keysRes, usageRes, mfaRes] = await Promise.all([
				apiRequest<ApiKeyInfo[]>('/api/v1/api-keys'),
				apiRequest<StorageUsage>('/api/v1/storage/usage'),
				apiRequest<{ enabled: boolean }>('/api/v1/auth/mfa')
			]);
			apiKeys = keysRes;
			storage = usageRes;
			mfaEnabled = mfaRes.enabled;
		} catch {
			// ignore transient errors
		}

		if (authStore.user?.role === 'admin') {
			try {
				const [srv, sys, usr] = await Promise.all([
					apiRequest<ServerSettings>('/api/v1/settings/server'),
					apiRequest<SystemInfo>('/api/v1/system/info'),
					apiRequest<ManagedUser[]>('/api/v1/users')
				]);
				serverSettings = srv;
				systemInfo = sys;
				managedUsers = usr;
				try {
					semanticStatus = await apiRequest<SemanticStatus>('/api/v1/semantic/status');
				} catch {
					// status is optional when semantic search is not configured
				}
			} catch {
				// ignore when not authorized or offline
			}
		}
	}

	async function loadJobs() {
		if (!authStore.token) return;
		try {
			downloadJobs = await apiRequest<DownloadJob[]>('/api/v1/jobs');
		} catch {
			// ignore transient errors
		}
	}

	async function createKey(event: SubmitEvent) {
		event.preventDefault();
		keyError = null;
		newPlaintextKey = null;
		try {
			const res = await apiRequest<{ api_key: ApiKeyInfo; plaintext_key: string }>(
				'/api/v1/api-keys',
				{
					method: 'POST',
					body: JSON.stringify({ name: keyName })
				}
			);
			newPlaintextKey = res.plaintext_key;
			keyName = '';
			await loadAccountData();
		} catch (err) {
			keyError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function revokeKey(id: number) {
		keyError = null;
		try {
			await apiRequest(`/api/v1/api-keys/${id}`, { method: 'DELETE' });
			await loadAccountData();
		} catch (err) {
			keyError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function changePassword(event: SubmitEvent) {
		event.preventDefault();
		passwordBusy = true;
		try {
			await apiRequest('/api/v1/auth/password', {
				method: 'PATCH',
				body: JSON.stringify({
					current_password: currentPassword,
					new_password: newPassword
				})
			});
			setAuthToken(SESSION_TOKEN, authStore.user);
			currentPassword = '';
			newPassword = '';
			toast(t.settings.passwordUpdated);
			await loadAccountData();
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			passwordBusy = false;
		}
	}

	async function createInvite() {
		inviteBusy = true;
		inviteCode = null;
		try {
			const res = await apiRequest<{ code: string }>('/api/v1/invites', {
				method: 'POST',
				body: JSON.stringify({ role: inviteRole, expires_in_hours: 72 })
			});
			inviteCode = res.code;
			toast(t.settings.inviteCreated);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			inviteBusy = false;
		}
	}

	async function toggleUserDisabled(target: ManagedUser) {
		try {
			const updated = await apiRequest<ManagedUser>(`/api/v1/users/${target.id}`, {
				method: 'PATCH',
				body: JSON.stringify({ disabled: !target.disabled })
			});
			managedUsers = managedUsers.map((u) => (u.id === updated.id ? updated : u));
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	async function updateUserRole(target: ManagedUser, role: string) {
		try {
			const updated = await apiRequest<ManagedUser>(`/api/v1/users/${target.id}`, {
				method: 'PATCH',
				body: JSON.stringify({ role })
			});
			managedUsers = managedUsers.map((u) => (u.id === updated.id ? updated : u));
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	async function saveServerSettings(event: SubmitEvent) {
		event.preventDefault();
		savingServer = true;
		try {
			const payload: Record<string, unknown> = { ...serverSettings };
			delete payload.transcription_api_key_set;
			if (transcriptionClearKey) {
				payload.transcription_api_key = '';
			} else if (!serverSettings.transcription_api_key) {
				delete payload.transcription_api_key;
			}
			delete payload.embedding_api_key_set;
			if (embeddingClearKey) {
				payload.embedding_api_key = '';
			} else if (!serverSettings.embedding_api_key) {
				delete payload.embedding_api_key;
			}
			delete payload.rag_api_key_set;
			if (ragClearKey) {
				payload.rag_api_key = '';
			} else if (!serverSettings.rag_api_key) {
				delete payload.rag_api_key;
			}
			serverSettings = await apiRequest<ServerSettings>('/api/v1/settings/server', {
				method: 'PATCH',
				body: JSON.stringify(payload)
			});
			transcriptionClearKey = false;
			embeddingClearKey = false;
			ragClearKey = false;
			toast(t.podcasts.saved);
			await loadSemanticStatus();
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			savingServer = false;
		}
	}

	async function testTranscription() {
		testingTranscription = true;
		try {
			await apiRequest('/api/v1/settings/transcription/test', { method: 'POST' });
			toast(t.settings.transcriptionTestSucceeded);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			testingTranscription = false;
		}
	}

	async function testEmbedding() {
		testingEmbedding = true;
		try {
			await apiRequest('/api/v1/settings/embedding/test', { method: 'POST' });
			toast(t.settings.embeddingTestSucceeded);
			await loadSemanticStatus();
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			testingEmbedding = false;
		}
	}

	async function testWebhook() {
		testingWebhook = true;
		try {
			await apiRequest('/api/v1/settings/webhook/test', {
				method: 'POST',
				body: JSON.stringify({ url: serverSettings.webhook_url })
			});
			toast(t.settings.webhookTestSucceeded);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			testingWebhook = false;
		}
	}

	async function downloadBackup() {
		if (!authStore.token) return;
		try {
			const res = await fetch(withBase('/api/v1/system/backup'), {
				headers: usesApiKeyHeader(authStore.token) ? { 'X-API-Key': authStore.token } : {}
			});
			if (!res.ok) throw new Error(`HTTP ${res.status}`);
			const blob = await res.blob();
			const url = URL.createObjectURL(blob);
			const a = document.createElement('a');
			a.href = url;
			a.download = 'mion-backup.sqlite';
			a.click();
			URL.revokeObjectURL(url);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}

	async function startMfaSetup() {
		mfaBusy = true;
		mfaError = null;
		try {
			const res = await apiRequest<{ secret: string }>('/api/v1/auth/mfa/setup', { method: 'POST' });
			mfaSetupSecret = res.secret;
		} catch (err) {
			mfaError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			mfaBusy = false;
		}
	}

	async function enableMfa(event: SubmitEvent) {
		event.preventDefault();
		mfaBusy = true;
		mfaError = null;
		try {
			const res = await apiRequest<{ enabled: boolean; recovery_codes: string[] }>(
				'/api/v1/auth/mfa/enable',
				{ method: 'POST', body: JSON.stringify({ code: mfaCodeInput }) }
			);
			mfaEnabled = res.enabled;
			mfaRecoveryCodes = res.recovery_codes;
			mfaSetupSecret = null;
			mfaCodeInput = '';
		} catch (err) {
			mfaError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			mfaBusy = false;
		}
	}

	async function disableMfa(event: SubmitEvent) {
		event.preventDefault();
		mfaBusy = true;
		mfaError = null;
		try {
			await apiRequest('/api/v1/auth/mfa/disable', {
				method: 'POST',
				body: JSON.stringify({ password: mfaDisablePassword })
			});
			mfaEnabled = false;
			mfaDisablePassword = '';
			mfaRecoveryCodes = null;
		} catch (err) {
			mfaError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			mfaBusy = false;
		}
	}

	async function loadSemanticStatus() {
		try {
			semanticStatus = await apiRequest<SemanticStatus>('/api/v1/semantic/status');
		} catch {
			// keep the last known status
		}
	}

	async function reindexSemantic() {
		semanticBusy = true;
		try {
			await apiRequest('/api/v1/semantic/reindex', { method: 'POST' });
			toast(t.settings.semanticReindexDone);
			await loadSemanticStatus();
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			semanticBusy = false;
		}
	}

	async function signOut() {
		await apiRequest('/api/v1/auth/logout', { method: 'POST' }).catch(() => {});
		setAuthToken(null, null);
		apiKeys = [];
		storage = null;
		managedUsers = [];
		systemInfo = null;
		activeSection = 'general';
		await goto(withBase('/'));
	}

	async function resizeAvatar(file: File): Promise<string> {
		const allowed = ['image/png', 'image/jpeg', 'image/webp', 'image/gif'];
		if (!allowed.includes(file.type) || file.size > 5 * 1024 * 1024) {
			throw new Error('invalid avatar');
		}
		const bitmap = await createImageBitmap(file);
		try {
			const size = 192;
			const canvas = document.createElement('canvas');
			canvas.width = size;
			canvas.height = size;
			const ctx = canvas.getContext('2d');
			if (!ctx) throw new Error('canvas unavailable');
			const scale = Math.max(size / bitmap.width, size / bitmap.height);
			const width = bitmap.width * scale;
			const height = bitmap.height * scale;
			ctx.drawImage(bitmap, (size - width) / 2, (size - height) / 2, width, height);
			let dataUrl = canvas.toDataURL('image/webp', 0.85);
			if (!dataUrl.startsWith('data:image/webp')) dataUrl = canvas.toDataURL('image/png');
			if (dataUrl.length > 400_000) dataUrl = canvas.toDataURL('image/jpeg', 0.7);
			if (dataUrl.length > 400_000) throw new Error('avatar too large');
			return dataUrl;
		} finally {
			bitmap.close();
		}
	}

	async function saveAvatar(avatar: string) {
		avatarBusy = true;
		try {
			const updated = await apiRequest<User>('/api/v1/auth/profile', {
				method: 'PATCH',
				body: JSON.stringify({ avatar })
			});
			authStore.user = updated;
			toast(t.settings.profileUpdated);
		} catch (err) {
			toast.error(
				err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR
			);
		} finally {
			avatarBusy = false;
		}
	}

	async function onAvatarSelected(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file) return;
		try {
			await saveAvatar(await resizeAvatar(file));
		} catch {
			toast.error(t.settings.profileIconInvalid);
		} finally {
			input.value = '';
		}
	}

	async function generateFeedUrl() {
		feedBusy = true;
		feedError = null;
		try {
			const res = await apiRequest<{ feed_url: string }>('/api/v1/feeds/downloaded/token', {
				method: 'POST'
			});
			feedUrl = res.feed_url;
		} catch (err) {
			feedError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			feedBusy = false;
		}
	}

	async function exportOpml() {
		if (!authStore.token) return;
		opmlBusy = true;
		try {
			const res = await fetch(withBase('/api/v1/opml/export'), {
				headers: usesApiKeyHeader(authStore.token) ? { 'X-API-Key': authStore.token } : {}
			});
			if (!res.ok) throw new Error(`HTTP ${res.status}`);
			const blob = await res.blob();
			const url = URL.createObjectURL(blob);
			const a = document.createElement('a');
			a.href = url;
			a.download = 'mion-subscriptions.opml';
			a.click();
			URL.revokeObjectURL(url);
		} catch {
			toast.error(t.settings.opmlFailed);
		} finally {
			opmlBusy = false;
		}
	}

	async function importOpml(event: Event) {
		const target = event.currentTarget as HTMLInputElement;
		const file = target.files?.[0];
		if (!file || !authStore.token) return;
		opmlBusy = true;
		try {
			const opml = await file.text();
			const res = await apiRequest<{ imported: number; skipped: number; failed: number }>(
				'/api/v1/opml/import',
				{
					method: 'POST',
					body: JSON.stringify({ opml })
				}
			);
			toast(`${t.settings.opmlImported}: +${res.imported} / skip ${res.skipped} / err ${res.failed}`);
		} catch {
			toast.error(t.settings.opmlFailed);
		} finally {
			opmlBusy = false;
			target.value = '';
		}
	}

	async function runMaintenance() {
		maintenanceBusy = true;
		try {
			const res = await apiRequest<{
				refreshed_podcasts: number;
				new_episodes: number;
				downloaded: number;
				cleaned_up: number;
			}>('/api/v1/maintenance/run', { method: 'POST' });
			toast(
				`${t.settings.maintenanceDone}: ${res.refreshed_podcasts} shows / +${res.new_episodes} eps / DL ${res.downloaded} / clean ${res.cleaned_up}`
			);
			await loadAccountData();
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			maintenanceBusy = false;
		}
	}

	onMount(() => {
		void (async () => {
			if (authStore.token && !authStore.user) {
				try {
					authStore.user = await apiRequest<User>('/api/v1/auth/me');
				} catch {
					// ignore
				}
			}
			await loadAccountData();
			await loadJobs();
		})();
		const timer = setInterval(() => {
			if (downloadJobs.some((job) => job.status === 'running')) void loadJobs();
		}, 2000);
		return () => clearInterval(timer);
	});
</script>

<div class="flex flex-col gap-6">
	<header class="flex flex-col gap-1 border-b border-border pb-4">
		<h1 class="text-2xl font-medium tracking-tight">{t.settings.title}</h1>
		<p class="text-sm text-muted-foreground">{t.settings.subtitle}</p>
	</header>

	<div class="grid grid-cols-1 gap-6 md:grid-cols-[240px_minmax(0,1fr)] lg:gap-8">
		<div class="md:hidden">
			<Select.Root
				type="single"
				value={activeSection}
				onValueChange={(value) => {
					if (value) activeSection = value as SectionId;
				}}
			>
				<Select.Trigger class="w-full" aria-label={t.settings.title}>{currentSectionLabel}</Select.Trigger>
				<Select.Content>
					<Select.Group>
						{#each sections as section (section.id)}
							<Select.Item value={section.id} label={section.label} />
						{/each}
					</Select.Group>
				</Select.Content>
			</Select.Root>
		</div>

		<nav
			aria-label={t.settings.title}
			class="hidden md:sticky md:top-20 md:flex md:flex-col md:gap-1 md:self-start"
		>
			{#each sections as section (section.id)}
				<button
					type="button"
					onclick={() => (activeSection = section.id)}
					aria-current={activeSection === section.id ? 'page' : undefined}
					class="flex h-9 items-center gap-2 rounded-md px-3 text-start text-sm transition-colors {activeSection ===
					section.id
						? 'bg-secondary text-foreground'
						: 'text-muted-foreground hover:bg-muted/50 hover:text-foreground'}"
				>
					<span class="flex h-3 w-3 shrink-0 items-end justify-center gap-[2px]" aria-hidden="true">
						{#if activeSection === section.id}
							<span class="h-1.5 w-0.5 rounded-full bg-primary"></span>
							<span class="h-3 w-0.5 rounded-full bg-primary"></span>
							<span class="h-2 w-0.5 rounded-full bg-primary"></span>
						{/if}
					</span>
					<span class="truncate">{section.label}</span>
				</button>
			{/each}
		</nav>

		<div class="min-w-0">
			{#if activeSection === 'general'}
				<section class="flex flex-col gap-4">
					<div class="grid gap-4 lg:grid-cols-[minmax(0,1fr)_17rem]">
						<div class="divide-y divide-border rounded-xl border border-border bg-card">
							<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
								<span class="text-sm font-medium">{t.settings.appearance}</span>
								<ToggleGroup.Root
									type="single"
									variant="outline"
									size="sm"
									value={themeState.mode}
									onValueChange={(value) => {
										if (value) applyTheme(value as ThemeMode);
									}}
									aria-label={t.settings.appearance}
								>
									{#each themes as item (item.mode)}
										<ToggleGroup.Item value={item.mode}>{item.label}</ToggleGroup.Item>
									{/each}
								</ToggleGroup.Root>
							</div>

							<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
								<span class="text-sm font-medium">{t.settings.accent}</span>
								<div class="flex flex-wrap items-center gap-2">
									<div class="flex items-center gap-2" role="group" aria-label={t.settings.accent}>
										{#each accents as item (item.accent)}
											<button
												type="button"
												class="relative flex size-8 items-center justify-center rounded-full border border-border transition-shadow focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background {themeState.accent ===
												item.accent
													? 'ring-2 ring-foreground ring-offset-2 ring-offset-background'
													: 'hover:ring-2 hover:ring-ring/40 hover:ring-offset-2 hover:ring-offset-background'}"
												style={`background-color: ${item.color}`}
												aria-label={item.label}
												title={item.label}
												aria-pressed={themeState.accent === item.accent}
												onclick={() => applyAccent(item.accent)}
											>
												{#if themeState.accent === item.accent}
													<CheckIcon class="size-4 text-white drop-shadow" />
												{:else if item.accent === 'custom'}
													<PlusIcon class="size-3.5 text-white drop-shadow" />
												{/if}
											</button>
										{/each}
									</div>
									{#if themeState.accent === 'custom'}
										<Input
											type="color"
											class="h-8 w-14 cursor-pointer p-1"
											value={themeState.customColor}
											oninput={(event) => applyCustomAccent(event.currentTarget.value)}
											aria-label={t.settings.accentCustom}
										/>
									{/if}
								</div>
							</div>

							<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
								<span class="text-sm font-medium">{t.settings.density}</span>
								<ToggleGroup.Root
									type="single"
									variant="outline"
									size="sm"
									value={themeState.density}
									onValueChange={(value) => {
										if (value) applyDensity(value as ThemeDensity);
									}}
									aria-label={t.settings.density}
								>
									{#each densities as item (item.density)}
										<ToggleGroup.Item value={item.density}>{item.label}</ToggleGroup.Item>
									{/each}
								</ToggleGroup.Root>
							</div>

							<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
								<span class="text-sm font-medium">{t.settings.fontFamily}</span>
								<ToggleGroup.Root
									type="single"
									variant="outline"
									size="sm"
									value={themeState.font}
									onValueChange={(value) => {
										if (value) applyFont(value as ThemeFont);
									}}
									aria-label={t.settings.fontFamily}
								>
									{#each fonts as item (item.font)}
										<ToggleGroup.Item value={item.font}>{item.label}</ToggleGroup.Item>
									{/each}
								</ToggleGroup.Root>
							</div>

							<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
								<span class="text-sm font-medium">{t.settings.cornerRadius}</span>
								<ToggleGroup.Root
									type="single"
									variant="outline"
									size="sm"
									value={themeState.radius}
									onValueChange={(value) => {
										if (value) applyRadius(value as ThemeRadius);
									}}
									aria-label={t.settings.cornerRadius}
								>
									{#each radii as item (item.radius)}
										<ToggleGroup.Item value={item.radius}>{item.label}</ToggleGroup.Item>
									{/each}
								</ToggleGroup.Root>
							</div>

							<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
								<span class="text-sm font-medium">{t.settings.fontScale}</span>
								<ToggleGroup.Root
									type="single"
									variant="outline"
									size="sm"
									value={themeState.scale}
									onValueChange={(value) => {
										if (value) applyScale(value as ThemeScale);
									}}
									aria-label={t.settings.fontScale}
								>
									{#each scales as item (item.scale)}
										<ToggleGroup.Item value={item.scale}>{item.label}</ToggleGroup.Item>
									{/each}
								</ToggleGroup.Root>
							</div>
						</div>

						<aside
							class="flex flex-col gap-3 self-start rounded-xl border border-border bg-card p-4 lg:sticky lg:top-20"
							aria-hidden="true"
						>
							<span class="text-xs text-muted-foreground">{t.player.preview}</span>
							<div class="flex items-center gap-3">
								<div class="flex size-12 shrink-0 items-center justify-center rounded-md bg-secondary text-secondary-foreground">
									<PlayIcon class="size-4" />
								</div>
								<div class="min-w-0">
									<p class="truncate text-sm font-medium">
										{t.episode.episodeNumber} 42
									</p>
									<p class="truncate text-xs text-muted-foreground">Mion</p>
								</div>
							</div>
							<div class="flex h-6 items-center gap-1">
								{#each [8, 12, 16, 24, 16, 12, 8, 12, 8] as height, index (index)}
									<span
										class="w-1 rounded-full {index === 3 ? 'bg-primary' : 'bg-muted-foreground/25'}"
										style={`height: ${height}px`}
									></span>
								{/each}
							</div>
							<div class="h-1 rounded-full bg-muted">
								<div class="h-1 w-1/3 rounded-full bg-primary"></div>
							</div>
							<div class="flex items-center justify-between gap-3">
								<span class="font-mono text-xs tabular-nums text-muted-foreground">
									12:34 / 48:20
								</span>
								<div class="flex items-center gap-1.5">
									<span class="rounded border border-border px-1.5 py-0.5 font-mono text-xs tabular-nums">
										1x
									</span>
									<span class="flex size-7 items-center justify-center rounded-full bg-primary text-primary-foreground">
										<PlayIcon class="size-3" />
									</span>
								</div>
							</div>
						</aside>
					</div>

					<div class="rounded-xl border border-border bg-card">
						<div class="border-b border-border px-4 py-3">
							<h3 class="text-sm font-medium">{t.settings.themePresets}</h3>
						</div>
						<div class="flex flex-col gap-3 p-4">
							<form
								class="flex flex-wrap items-center gap-2"
								onsubmit={(event) => {
									event.preventDefault();
									if (!saveThemePreset(presetName)) return;
									presetName = '';
									toast(t.settings.presetSaved);
								}}
							>
								<Input
									value={presetName}
									oninput={(event) => (presetName = event.currentTarget.value)}
									placeholder={t.settings.presetNamePlaceholder}
									class="w-52"
									maxlength={40}
								/>
								<Button type="submit" size="sm" variant="outline">{t.settings.savePreset}</Button>
							</form>
							{#if themePresets.length === 0}
								<p class="text-xs text-muted-foreground">{t.settings.presetEmpty}</p>
							{:else}
								<ul class="divide-y divide-border rounded-md border border-border">
									{#each themePresets as preset (preset.id)}
										<li class="flex items-center justify-between gap-3 px-3 py-2">
											<span class="truncate text-sm">{preset.name}</span>
											<div class="flex shrink-0 items-center gap-1">
												<Button size="sm" variant="ghost" onclick={() => applyThemePreset(preset.id)}>
													{t.settings.applyPreset}
												</Button>
												<Button size="sm" variant="ghost" onclick={() => deleteThemePreset(preset.id)}>
													{t.settings.deletePreset}
												</Button>
											</div>
										</li>
									{/each}
								</ul>
							{/if}
						</div>
					</div>

					<div class="flex items-center justify-between gap-4 rounded-xl border border-border bg-card px-4 py-3">
						<span class="text-sm font-medium">{t.settings.language}</span>
						<Select.Root
							type="single"
							value={i18n.locale}
							onValueChange={(value) => void setLocale(value as Locale)}
						>
							<Select.Trigger class="w-52" aria-label={t.settings.language}>
								{currentLocaleLabel}
							</Select.Trigger>
							<Select.Content>
								<Select.Group>
									{#each LOCALES as locale (locale.code)}
										<Select.Item value={locale.code} label={locale.label} />
									{/each}
								</Select.Group>
							</Select.Content>
						</Select.Root>
					</div>
				</section>
			{:else if activeSection === 'playback'}
				<section class="flex flex-col gap-4">
					<h2 class="text-base font-medium">{t.settings.sectionPlayback}</h2>
					<div class="divide-y divide-border rounded-xl border border-border bg-card">
						<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
							<span class="text-sm font-medium">{t.settings.playbackSpeed}</span>
							<div class="flex w-full flex-col gap-1.5 sm:w-80">
								<div class="flex items-center gap-3">
									<Slider
										type="single"
										min={0.5}
										max={3}
										step={0.05}
										value={player.speed}
										onValueChange={(value) => {
											if (typeof value === 'number') setSpeed(value);
										}}
										aria-label={t.settings.playbackSpeed}
										class="flex-1"
									/>
									<span class="w-12 shrink-0 text-end font-mono text-sm tabular-nums">
										{player.speed.toFixed(2).replace(/\.?0+$/, '')}x
									</span>
								</div>
								<div class="flex items-center justify-between font-mono text-xs text-muted-foreground">
									<span>0.5x</span>
									<span>3x</span>
								</div>
							</div>
						</div>

						<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
							<span class="text-sm font-medium">{t.settings.skipBackForward}</span>
							<div class="flex items-center gap-2 sm:justify-end">
								<Select.Root
									type="single"
									value={String(player.skipBackSeconds)}
									onValueChange={(v) => setSkipSeconds(Number(v), player.skipForwardSeconds)}
								>
									<Select.Trigger class="w-24 font-mono tabular-nums">-{player.skipBackSeconds}s</Select.Trigger>
									<Select.Content>
										<Select.Group>
											{#each skipChoices as sec (sec)}
												<Select.Item value={String(sec)} label={`-${sec}s`} />
											{/each}
										</Select.Group>
									</Select.Content>
								</Select.Root>
								<Select.Root
									type="single"
									value={String(player.skipForwardSeconds)}
									onValueChange={(v) => setSkipSeconds(player.skipBackSeconds, Number(v))}
								>
									<Select.Trigger class="w-24 font-mono tabular-nums">+{player.skipForwardSeconds}s</Select.Trigger>
									<Select.Content>
										<Select.Group>
											{#each skipChoices as sec (sec)}
												<Select.Item value={String(sec)} label={`+${sec}s`} />
											{/each}
										</Select.Group>
									</Select.Content>
								</Select.Root>
							</div>
						</div>

						<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
							<span class="text-sm font-medium">{t.settings.autoCompleteRemaining}</span>
							<ToggleGroup.Root
								type="single"
								variant="outline"
								size="sm"
								value={String(player.autoCompleteRemainingSeconds)}
								onValueChange={(v) => {
									if (v) setAutoCompleteRemaining(Number(v));
								}}
							>
								{#each completeChoices as sec (sec)}
									<ToggleGroup.Item value={String(sec)} class="font-mono tabular-nums">
										{sec}s
									</ToggleGroup.Item>
								{/each}
							</ToggleGroup.Root>
						</div>

						<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
							<span class="text-sm font-medium">{t.settings.defaultSkipIntroOutro}</span>
							<div class="flex items-center gap-2 sm:justify-end">
								<Input
									type="number"
									min="0"
									max="600"
									class="w-24 font-mono tabular-nums"
									value={player.defaultSkipIntroSeconds}
									onchange={(e) =>
										setDefaultSkipIntroOutro(
											Number((e.currentTarget as HTMLInputElement).value) || 0,
											player.defaultSkipOutroSeconds
										)}
									aria-label={t.podcasts.skipIntro}
								/>
								<Input
									type="number"
									min="0"
									max="600"
									class="w-24 font-mono tabular-nums"
									value={player.defaultSkipOutroSeconds}
									onchange={(e) =>
										setDefaultSkipIntroOutro(
											player.defaultSkipIntroSeconds,
											Number((e.currentTarget as HTMLInputElement).value) || 0
										)}
									aria-label={t.podcasts.skipOutro}
								/>
							</div>
						</div>

						<div class="flex items-center justify-between gap-4 px-4 py-3">
							<span class="text-sm font-medium">{t.settings.skipAds}</span>
							<Switch checked={player.skipAds} onCheckedChange={toggleSkipAds} />
						</div>

						<div class="flex items-center justify-between gap-4 px-4 py-3">
							<span class="text-sm font-medium">{t.settings.autoPlayNext}</span>
							<Switch checked={player.autoPlay} onCheckedChange={toggleAutoPlay} />
						</div>

						<div class="flex items-center justify-between gap-4 px-4 py-3">
							<span class="text-sm font-medium">{t.player.voiceBoost}</span>
							<Switch
								checked={player.voiceBoost}
								onCheckedChange={() => {
									if (!toggleVoiceBoost()) {
										toast(t.player.voiceBoostRequiresLocal);
									}
								}}
							/>
						</div>

						<div class="flex items-center justify-between gap-4 px-4 py-3">
							<span class="text-sm font-medium">{t.queue.remaining}</span>
							<Switch checked={player.showRemaining} onCheckedChange={toggleShowRemaining} />
						</div>
					</div>
				</section>
			{:else if activeSection === 'account' && authStore.token}
				<div class="flex flex-col gap-4">
					<h2 class="text-base font-medium">{t.settings.sectionAccount}</h2>

					<div class="flex flex-col gap-4 rounded-xl border border-border bg-card px-4 py-4 sm:flex-row sm:items-center sm:justify-between">
						<div class="flex items-center gap-4">
							<div
								class="flex size-16 shrink-0 items-center justify-center overflow-hidden rounded-full border border-border bg-secondary text-lg font-medium text-secondary-foreground"
							>
								{#if authStore.user?.avatar}
									<img src={avatarSrc(authStore.user.avatar)} alt="" class="size-full object-cover" />
								{:else}
									{(authStore.user?.name || authStore.user?.email || '?')
										.slice(0, 1)
										.toUpperCase()}
								{/if}
							</div>
							<div class="flex min-w-0 flex-col gap-0.5">
								<span class="text-sm font-medium">{t.settings.profileIcon}</span>
								<span class="text-xs text-muted-foreground">{t.settings.profileIconHint}</span>
							</div>
						</div>
						<div class="flex flex-wrap items-center gap-2">
							<input
								bind:this={avatarInputEl}
								type="file"
								accept="image/png,image/jpeg,image/webp,image/gif"
								class="hidden"
								onchange={onAvatarSelected}
							/>
							<Button
								type="button"
								variant="outline"
								size="sm"
								disabled={avatarBusy}
								onclick={() => avatarInputEl?.click()}
							>
								{t.settings.uploadIcon}
							</Button>
							{#if authStore.user?.avatar}
								<Button
									type="button"
									variant="ghost"
									size="sm"
									disabled={avatarBusy}
									onclick={() => void saveAvatar('')}
								>
									{t.settings.removeIcon}
								</Button>
							{/if}
						</div>
					</div>

					<section class="rounded-xl border border-border bg-card">
						<div class="border-b border-border px-4 py-3">
							<h3 class="text-sm font-medium">{t.settings.apiKeys}</h3>
							<p class="text-xs text-muted-foreground">{t.settings.apiKeysDescription}</p>
						</div>
						<div class="flex flex-col gap-3 p-4">
							<form class="flex max-w-md items-center gap-2" onsubmit={createKey}>
								<Input bind:value={keyName} placeholder={t.settings.keyNamePlaceholder} required />
								<Button type="submit" variant="outline" class="shrink-0">{t.settings.createKey}</Button>
							</form>

							{#if newPlaintextKey}
								<div class="border-s-2 border-primary bg-muted/40 px-3 py-2">
									<p class="mb-1 text-xs text-muted-foreground">{t.settings.copyOnceNotice}</p>
									<code class="break-all font-mono text-xs">{newPlaintextKey}</code>
								</div>
							{/if}
							{#if keyError}
								<p class="text-sm text-destructive">{keyError}</p>
							{/if}
							{#if apiKeys.length === 0}
								<p class="text-xs text-muted-foreground">{t.settings.noKeys}</p>
							{:else}
								<ul class="divide-y divide-border rounded-md border border-border">
									{#each apiKeys as key (key.id)}
										<li class="flex items-center justify-between gap-4 px-3 py-2">
											<div class="flex min-w-0 flex-col">
												<span class="truncate text-sm font-medium">{key.name}</span>
												<span class="font-mono text-xs text-muted-foreground">{key.key_prefix}…</span>
											</div>
											{#if key.revoked_at}
												<Badge variant="secondary">{t.settings.revoked}</Badge>
											{:else if isCurrentKey(key)}
												<Badge variant="outline">{t.settings.currentKey}</Badge>
											{:else}
												<Button size="sm" variant="ghost" onclick={() => void revokeKey(key.id)}>
													{t.settings.revoke}
												</Button>
											{/if}
										</li>
									{/each}
								</ul>
							{/if}
						</div>
					</section>

					<section class="divide-y divide-border rounded-xl border border-border bg-card">
						<div class="flex flex-col gap-3 px-4 py-4">
							<span class="text-sm font-medium">{t.settings.changePassword}</span>
							<form class="grid max-w-xl gap-2 sm:grid-cols-[1fr_1fr_auto]" onsubmit={changePassword}>
								<Input
									type="password"
									bind:value={currentPassword}
									placeholder={t.settings.currentPassword}
									required
								/>
								<Input
									type="password"
									bind:value={newPassword}
									placeholder={t.settings.newPassword}
									required
								/>
								<Button type="submit" variant="outline" disabled={passwordBusy}>
									{t.common.save}
								</Button>
							</form>
						</div>

						<div class="flex items-center justify-between gap-4 px-4 py-3">
							<span class="truncate text-sm text-muted-foreground">
								{authStore.user?.email ?? t.auth.signedInAs}
							</span>
							<Button variant="outline" size="sm" onclick={signOut}>
								<LogOutIcon class="size-3.5" />
								{t.auth.signOut}
							</Button>
						</div>

						<div class="flex flex-col gap-3 px-4 py-4">
							<div class="flex flex-col gap-0.5">
								<span class="text-sm font-medium">{t.settings.mfa}</span>
								<span class="text-xs text-muted-foreground">{t.settings.mfaDescription}</span>
							</div>
							{#if mfaEnabled}
								<p class="text-sm">{t.settings.mfaEnabled}</p>
								<form class="flex max-w-md flex-col gap-2 sm:flex-row" onsubmit={disableMfa}>
									<Input
										type="password"
										bind:value={mfaDisablePassword}
										placeholder={t.settings.mfaDisablePassword}
										required
									/>
									<Button type="submit" variant="outline" disabled={mfaBusy}>
										{t.settings.mfaDisable}
									</Button>
								</form>
							{:else}
								<p class="text-sm text-muted-foreground">{t.settings.mfaNotEnabled}</p>
								{#if !mfaSetupSecret}
									<div>
										<Button variant="outline" size="sm" disabled={mfaBusy} onclick={() => void startMfaSetup()}>
											{t.settings.mfaEnable}
										</Button>
									</div>
								{:else}
									<div class="flex max-w-md flex-col gap-2 rounded-md border border-border p-3">
										<span class="text-xs text-muted-foreground">{t.settings.mfaScanHint}</span>
										<span class="text-xs font-medium">{t.settings.mfaSecret}</span>
										<code class="break-all font-mono text-sm">{mfaSetupSecret}</code>
										<form class="flex flex-col gap-2 sm:flex-row" onsubmit={enableMfa}>
											<Input
												inputmode="numeric"
												autocomplete="one-time-code"
												placeholder={t.settings.mfaCode}
												bind:value={mfaCodeInput}
												required
											/>
											<Button type="submit" disabled={mfaBusy}>{t.settings.mfaEnable}</Button>
										</form>
									</div>
								{/if}
							{/if}
							{#if mfaRecoveryCodes}
								<div class="flex max-w-md flex-col gap-1 rounded-md bg-muted/60 p-3">
									<span class="text-xs font-medium">{t.settings.mfaRecoveryCodes}</span>
									<code class="grid grid-cols-2 gap-1 font-mono text-xs">
										{#each mfaRecoveryCodes as code (code)}
											<span>{code}</span>
										{/each}
									</code>
								</div>
							{/if}
							{#if mfaError}
								<p class="text-sm text-destructive">{mfaError}</p>
							{/if}
						</div>
					</section>

					<section class="rounded-xl border border-border bg-card">
						<div class="flex flex-wrap items-center justify-between gap-2 border-b border-border px-4 py-3">
							<h3 class="text-sm font-medium">{t.settings.apiMcp}</h3>
							<div class="flex flex-wrap items-center gap-3 font-mono text-xs text-muted-foreground">
								<a
									href={withBase('/api/v1/openapi.json')}
									target="_blank"
									rel="noreferrer"
									class="inline-flex items-center gap-1 hover:text-foreground"
								>
									/api/v1/openapi.json
									<ExternalLinkIcon class="size-3" />
								</a>
								<a
									href={withBase('/api/v1/mcp')}
									target="_blank"
									rel="noreferrer"
									class="inline-flex items-center gap-1 hover:text-foreground"
								>
									/api/v1/mcp
									<ExternalLinkIcon class="size-3" />
								</a>
							</div>
						</div>
						<div class="p-4">
							<pre class="overflow-x-auto rounded-md border border-border bg-muted/40 p-3 font-mono text-xs leading-relaxed text-foreground">{JSON.stringify({
								mcpServers: {
									mion: {
										url: typeof window !== 'undefined' ? `${window.location.origin}${withBase('/api/v1/mcp')}` : '/api/v1/mcp',
										headers: { 'X-API-Key': '<YOUR_API_KEY>' }
									}
								}
							}, null, 2)}</pre>
						</div>
					</section>

					{#if isAdmin}
						<section class="rounded-xl border border-border bg-card">
							<div class="border-b border-border px-4 py-3">
								<h3 class="text-sm font-medium">{t.settings.invitesUsers}</h3>
							</div>
							<div class="flex flex-col gap-3 p-4">
								<div class="flex flex-wrap items-center gap-2">
									<Select.Root
										type="single"
										value={inviteRole}
										onValueChange={(v) => (inviteRole = v)}
									>
										<Select.Trigger class="w-28">{inviteRole}</Select.Trigger>
										<Select.Content>
											<Select.Group>
												{#each roleOptions as role (role)}
													<Select.Item value={role} label={role} />
												{/each}
											</Select.Group>
										</Select.Content>
									</Select.Root>
									<Button variant="outline" disabled={inviteBusy} onclick={() => void createInvite()}>
										{t.settings.createInvite}
									</Button>
								</div>
								{#if inviteCode}
									<code class="break-all rounded-md border border-border bg-muted/40 px-3 py-2 font-mono text-xs">{inviteCode}</code>
								{/if}
								<ul class="divide-y divide-border rounded-md border border-border">
									{#each managedUsers as u (u.id)}
										<li class="flex flex-wrap items-center justify-between gap-3 px-3 py-2">
											<div class="flex min-w-0 flex-col">
												<span class="truncate text-sm font-medium">{u.name}</span>
												<span class="truncate text-xs text-muted-foreground">{u.email}</span>
											</div>
											<div class="flex items-center gap-2">
												{#if u.disabled}
													<Badge variant="secondary">{t.settings.disabled}</Badge>
												{/if}
												{#if u.id === authStore.user?.id}
													<span class="font-mono text-xs text-muted-foreground">{u.role}</span>
												{:else}
													<Select.Root
														type="single"
														value={u.role}
														onValueChange={(v) => void updateUserRole(u, v)}
													>
														<Select.Trigger class="w-28" aria-label={t.settings.role}>{u.role}</Select.Trigger>
														<Select.Content>
															<Select.Group>
																{#each roleOptions as role (role)}
																	<Select.Item value={role} label={role} />
																{/each}
															</Select.Group>
														</Select.Content>
													</Select.Root>
													<Button
														size="sm"
														variant="ghost"
														onclick={() => void toggleUserDisabled(u)}
													>
														{u.disabled ? t.settings.enable : t.settings.disable}
													</Button>
												{/if}
											</div>
										</li>
									{/each}
								</ul>
							</div>
						</section>
					{/if}
				</div>
			{:else if activeSection === 'automation' && authStore.token && isAdmin}
				<section class="flex flex-col gap-4">
					<h2 class="text-base font-medium">{t.settings.sectionAutomation}</h2>
					<form class="flex flex-col gap-4" onsubmit={saveServerSettings}>
						<div class="rounded-xl border border-border bg-card">
							<div class="border-b border-border px-4 py-3">
								<h3 class="text-sm font-medium">{t.settings.maintenance}</h3>
							</div>
							<div class="divide-y divide-border">
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.refreshInterval}</span>
									<Input
										type="number"
										min="15"
										max="1440"
										class="w-full font-mono tabular-nums sm:w-32"
										bind:value={serverSettings.refresh_interval_minutes}
									/>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.autoCleanupDays}</span>
									<Input
										type="number"
										min="0"
										max="3650"
										class="w-full font-mono tabular-nums sm:w-32"
										bind:value={serverSettings.auto_cleanup_days}
									/>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.keepLatest}</span>
									<Input
										type="number"
										min="0"
										max="500"
										class="w-full font-mono tabular-nums sm:w-32"
										bind:value={serverSettings.keep_latest_per_podcast}
									/>
								</div>
								<div class="flex items-center justify-between gap-4 px-4 py-3">
									<span class="text-sm font-medium">{t.settings.deleteAfterPlayed}</span>
									<Switch bind:checked={serverSettings.delete_after_played} />
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
								<span class="text-sm font-medium">{t.settings.excludeKeywords}</span>
								<Input
								class="w-full sm:w-80"
								bind:value={serverSettings.exclude_keywords}
								placeholder="trailer, 予告, 広告"
								/>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
								<div class="flex flex-col gap-0.5">
									<span class="text-sm font-medium">{t.settings.downloadFilenameTemplate}</span>
									<span class="font-mono text-xs text-muted-foreground">{'{podcast} {episode} {episode_id} {date} {year}'}</span>
								</div>
								<Input
								class="w-full font-mono sm:w-80"
								bind:value={serverSettings.download_filename_template}
								placeholder={'ep-{episode_id}'}
								/>
								</div>
							</div>
						</div>

						<div class="divide-y divide-border rounded-xl border border-border bg-card">
							<div class="flex items-center justify-between gap-4 px-4 py-3">
								<span class="text-sm font-medium">{t.settings.webhookEnabled}</span>
								<Switch bind:checked={serverSettings.webhook_enabled} />
							</div>
							<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
								<span class="text-sm font-medium">{t.settings.webhookUrl}</span>
								<div class="flex w-full items-center gap-2 sm:w-96">
									<Input
										class="flex-1"
										bind:value={serverSettings.webhook_url}
										placeholder="https://ntfy.sh/your-topic"
									/>
									<Button
										type="button"
										variant="outline"
										class="shrink-0"
										disabled={testingWebhook}
										onclick={() => void testWebhook()}
									>
										{t.settings.testWebhook}
									</Button>
								</div>
							</div>
						</div>

						<div class="rounded-xl border border-border bg-card">
							<div class="border-b border-border px-4 py-3">
								<h3 class="text-sm font-medium">{t.settings.transcription}</h3>
							</div>
							<div class="divide-y divide-border">
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.transcriptionProvider}</span>
									<Select.Root
										type="single"
										value={serverSettings.transcription_provider || 'none'}
										onValueChange={(value) => {
											const next = String(value ?? 'none');
											serverSettings.transcription_provider = next === 'none' ? '' : next;
										}}
									>
										<Select.Trigger class="w-full sm:w-64" aria-label={t.settings.transcriptionProvider}>
											{serverSettings.transcription_provider || t.settings.transcriptionDisabled}
										</Select.Trigger>
										<Select.Content>
											<Select.Group>
												<Select.Item value="none" label={t.settings.transcriptionDisabled} />
												{#each transcriptionProviders as provider (provider)}
													<Select.Item value={provider} label={provider} />
												{/each}
											</Select.Group>
										</Select.Content>
									</Select.Root>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.transcriptionApiKey}</span>
									<div class="flex w-full items-center gap-2 sm:w-80">
										<Input
											type="password"
											autocomplete="off"
											bind:value={serverSettings.transcription_api_key}
											placeholder={serverSettings.transcription_api_key_set
												? t.settings.transcriptionApiKeySet
												: t.settings.transcriptionApiKeyPlaceholder}
										/>
										{#if serverSettings.transcription_api_key_set}
											<Button
												type="button"
												variant={transcriptionClearKey ? 'destructive' : 'outline'}
												class="shrink-0"
												onclick={() => (transcriptionClearKey = !transcriptionClearKey)}
											>
												{t.settings.transcriptionClearKey}
											</Button>
										{/if}
									</div>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.transcriptionBaseUrl}</span>
									<Input
										class="w-full sm:w-80"
										bind:value={serverSettings.transcription_base_url}
										placeholder="https://api.openai.com/v1"
									/>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.transcriptionModel}</span>
									<Input class="w-full sm:w-64" bind:value={serverSettings.transcription_model} />
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.transcriptionLanguage}</span>
									<Input class="w-full sm:w-32" bind:value={serverSettings.transcription_language} placeholder="ja" />
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.transcriptionLocalBinary}</span>
									<Input class="w-full sm:w-64" bind:value={serverSettings.transcription_local_binary} placeholder="whisper-cli" />
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.transcriptionLocalModel}</span>
									<Input
										class="w-full sm:w-80"
										bind:value={serverSettings.transcription_local_model}
										placeholder="/models/ggml-large-v3-turbo.bin"
									/>
								</div>
							</div>
							<div class="flex justify-end border-t border-border px-4 py-3">
								<Button
									type="button"
									variant="outline"
									disabled={testingTranscription}
									onclick={() => void testTranscription()}
								>
									{t.settings.testTranscription}
								</Button>
							</div>
						</div>

						<div class="rounded-xl border border-border bg-card">
							<div class="border-b border-border px-4 py-3">
								<h3 class="text-sm font-medium">{t.settings.embeddingTitle}</h3>
							</div>
							<div class="divide-y divide-border">
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.embeddingProvider}</span>
									<Select.Root
										type="single"
										value={serverSettings.embedding_provider || 'none'}
										onValueChange={(value) => {
											const next = String(value ?? 'none');
											serverSettings.embedding_provider = next === 'none' ? '' : next;
										}}
									>
										<Select.Trigger class="w-full sm:w-64" aria-label={t.settings.embeddingProvider}>
											{serverSettings.embedding_provider || t.settings.embeddingDisabled}
										</Select.Trigger>
										<Select.Content>
											<Select.Group>
												<Select.Item value="none" label={t.settings.embeddingDisabled} />
												{#each embeddingProviders as provider (provider)}
													<Select.Item value={provider} label={provider} />
												{/each}
											</Select.Group>
										</Select.Content>
									</Select.Root>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.embeddingApiKey}</span>
									<div class="flex w-full items-center gap-2 sm:w-80">
										<Input
											type="password"
											autocomplete="off"
											bind:value={serverSettings.embedding_api_key}
											placeholder={serverSettings.embedding_api_key_set
												? t.settings.embeddingApiKeySet
												: t.settings.embeddingApiKeyPlaceholder}
										/>
										{#if serverSettings.embedding_api_key_set}
											<Button
												type="button"
												variant={embeddingClearKey ? 'destructive' : 'outline'}
												class="shrink-0"
												onclick={() => (embeddingClearKey = !embeddingClearKey)}
											>
												{t.settings.embeddingClearKey}
											</Button>
										{/if}
									</div>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.embeddingBaseUrl}</span>
									<Input
										class="w-full sm:w-80"
										bind:value={serverSettings.embedding_base_url}
										placeholder="https://api.openai.com/v1"
									/>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.embeddingModel}</span>
									<Input
										class="w-full sm:w-64"
										bind:value={serverSettings.embedding_model}
										placeholder="text-embedding-3-small"
									/>
								</div>
							</div>
							<div class="flex flex-col gap-3 border-t border-border px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
								{#if semanticStatus}
									<div class="flex flex-wrap items-center gap-x-4 gap-y-1 text-xs text-muted-foreground">
										<span>{t.settings.semanticIndex}</span>
										<span class="font-mono tabular-nums">{semanticStatus.vector_backend}</span>
										<span class="font-mono tabular-nums">
											{t.settings.semanticChunks}: {semanticStatus.chunk_count}
										</span>
										<span class="font-mono tabular-nums">
											{t.settings.semanticEpisodes}: {semanticStatus.indexed_episodes}
										</span>
										{#if semanticStatus.needs_reindex}
											<span class="text-destructive">
												{t.settings.semanticNeedsReindex} ({semanticStatus.stale_chunks})
											</span>
										{:else}
											<span>{t.settings.semanticUpToDate}</span>
										{/if}
									</div>
								{/if}
								<div class="flex flex-wrap items-center justify-end gap-2">
									<Button
										type="button"
										variant="outline"
										disabled={testingEmbedding}
										onclick={() => void testEmbedding()}
									>
										{t.settings.testEmbedding}
									</Button>
									<Button
										type="button"
										variant="outline"
										disabled={semanticBusy}
										onclick={() => void reindexSemantic()}
									>
										{t.settings.semanticReindex}
									</Button>
								</div>
							</div>
						</div>

						<div class="rounded-xl border border-border bg-card">
							<div class="border-b border-border px-4 py-3">
								<h3 class="text-sm font-medium">{t.settings.ragTitle}</h3>
							</div>
							<div class="divide-y divide-border">
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.ragProvider}</span>
									<Select.Root
										type="single"
										value={serverSettings.rag_provider || 'none'}
										onValueChange={(value) => {
											const next = String(value ?? 'none');
											serverSettings.rag_provider = next === 'none' ? '' : next;
										}}
									>
										<Select.Trigger class="w-full sm:w-64" aria-label={t.settings.ragProvider}>
											{serverSettings.rag_provider || t.settings.embeddingDisabled}
										</Select.Trigger>
										<Select.Content>
											<Select.Group>
												<Select.Item value="none" label={t.settings.embeddingDisabled} />
												{#each embeddingProviders as provider (provider)}
													<Select.Item value={provider} label={provider} />
												{/each}
											</Select.Group>
										</Select.Content>
									</Select.Root>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.ragApiKey}</span>
									<div class="flex w-full items-center gap-2 sm:w-80">
										<Input
											type="password"
											autocomplete="off"
											bind:value={serverSettings.rag_api_key}
											placeholder={serverSettings.rag_api_key_set
												? t.settings.ragApiKeySet
												: t.settings.ragApiKeyPlaceholder}
										/>
										{#if serverSettings.rag_api_key_set}
											<Button
												type="button"
												variant={ragClearKey ? 'destructive' : 'outline'}
												class="shrink-0"
												onclick={() => (ragClearKey = !ragClearKey)}
											>
												{t.settings.ragClearKey}
											</Button>
										{/if}
									</div>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.ragBaseUrl}</span>
									<Input
										class="w-full sm:w-80"
										bind:value={serverSettings.rag_base_url}
										placeholder="https://api.openai.com/v1"
									/>
								</div>
								<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
									<span class="text-sm font-medium">{t.settings.ragModel}</span>
									<Input
										class="w-full sm:w-64"
										bind:value={serverSettings.rag_model}
										placeholder="gpt-4o-mini"
									/>
								</div>
							</div>
						</div>

						<div class="flex justify-end">
							<Button type="submit" disabled={savingServer}>{t.common.save}</Button>
						</div>
					</form>
				</section>
			{:else if activeSection === 'data' && authStore.token}
				<div class="flex flex-col gap-4">
					<h2 class="text-base font-medium">{t.settings.sectionStorage}</h2>

					<div class="divide-y divide-border rounded-xl border border-border bg-card">
						<div class="flex items-center justify-between gap-4 px-4 py-3">
							<span class="text-sm font-medium">{t.settings.opml}</span>
							<div class="flex items-center gap-2">
								<input
									bind:this={opmlInputEl}
									type="file"
									accept=".opml,.xml,application/xml,text/xml"
									class="hidden"
									onchange={(e) => void importOpml(e)}
								/>
								<Button
									variant="outline"
									size="sm"
									disabled={opmlBusy}
									onclick={() => opmlInputEl?.click()}
								>
									{t.settings.opmlImport}
								</Button>
								<Button
									variant="outline"
									size="sm"
									disabled={opmlBusy}
									onclick={() => void exportOpml()}
								>
									{t.settings.opmlExport}
								</Button>
							</div>
						</div>

						<div class="flex flex-col gap-3 px-4 py-3">
							<div class="flex flex-col justify-between gap-3 sm:flex-row sm:items-center">
								<div class="flex flex-col gap-0.5">
									<span class="text-sm font-medium">{t.settings.downloadedFeed}</span>
									<span class="text-xs text-muted-foreground">{t.settings.downloadedFeedDescription}</span>
								</div>
								<Button
									variant="outline"
									size="sm"
									disabled={feedBusy}
									onclick={() => void generateFeedUrl()}
								>
									{t.settings.generateFeedUrl}
								</Button>
							</div>
							{#if feedUrl}
								<code class="break-all rounded-md border border-border bg-muted/40 px-3 py-2 font-mono text-xs">{feedUrl}</code>
							{/if}
							{#if feedError}
								<p class="text-sm text-destructive">{feedError}</p>
							{/if}
						</div>

						{#if isAdmin}
							<div class="flex items-center justify-between gap-4 px-4 py-3">
								<span class="text-sm font-medium">{t.settings.maintenance}</span>
								<Button
									variant="outline"
									size="sm"
									disabled={maintenanceBusy}
									onclick={() => void runMaintenance()}
								>
									{t.settings.maintenanceRun}
								</Button>
							</div>

							{#if systemInfo}
								<div class="grid grid-cols-2 gap-4 px-4 py-4 sm:grid-cols-4">
									<div class="flex flex-col gap-1">
										<p class="text-xs text-muted-foreground">{t.settings.version}</p>
										<p class="font-mono text-sm tabular-nums">{systemInfo.version}</p>
									</div>
									<div class="flex flex-col gap-1">
										<p class="text-xs text-muted-foreground">{t.settings.dbSize}</p>
										<p class="font-mono text-sm tabular-nums">{formatBytes(systemInfo.db_bytes)}</p>
									</div>
									<div class="flex flex-col gap-1">
										<p class="text-xs text-muted-foreground">{t.settings.podcastsEpisodes}</p>
										<p class="font-mono text-sm tabular-nums">
											{systemInfo.podcast_count} / {systemInfo.episode_count}
										</p>
									</div>
									<div class="flex flex-col gap-1">
										<p class="text-xs text-muted-foreground">{t.settings.failedFeeds}</p>
										<p class="font-mono text-sm tabular-nums">{systemInfo.failed_feeds}</p>
									</div>
								</div>

								{#if systemInfo.db_available}
									<div class="flex items-center justify-between gap-4 px-4 py-3">
										<span class="text-sm font-medium">{t.settings.sqliteBackup}</span>
										<Button variant="outline" size="sm" onclick={() => void downloadBackup()}>
											{t.settings.download}
										</Button>
									</div>
								{/if}
							{/if}
						{/if}
					</div>

					{#if storage}
						<section class="rounded-xl border border-border bg-card">
							<div class="flex items-baseline justify-between border-b border-border px-4 py-3">
								<h3 class="text-sm font-medium">{t.settings.storage}</h3>
								<span class="font-mono text-xs text-muted-foreground tabular-nums">
									{t.settings.totalUsed}: {formatBytes(storage.total_bytes)}
								</span>
							</div>
							{#if storage.podcasts.length === 0}
								<p class="px-4 py-3 font-mono text-sm text-muted-foreground">0 B</p>
							{:else}
								<ul class="divide-y divide-border">
									{#each storage.podcasts as item (item.podcast_id)}
										<li class="flex items-center justify-between gap-4 px-4 py-2.5 text-sm">
											<a href={withBase(`/podcasts/${item.podcast_id}`)} class="truncate font-medium hover:underline">
												{item.title}
											</a>
											<span class="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
												{item.episode_count} {t.common.episodes} · {formatBytes(item.bytes)}
											</span>
										</li>
									{/each}
								</ul>
							{/if}
						</section>
					{/if}

					<section class="rounded-xl border border-border bg-card">
						<div class="border-b border-border px-4 py-3">
							<h3 class="text-sm font-medium">{t.jobs.title}</h3>
						</div>
						{#if downloadJobs.length === 0}
						<p class="px-4 py-3 text-sm text-muted-foreground">{t.jobs.empty}</p>
						{:else}
						<ul class="divide-y divide-border">
						{#each downloadJobs.slice(0, 8) as job (job.id)}
						<li class="flex flex-col gap-1.5 px-4 py-2.5 text-sm">
						<div class="flex items-center justify-between gap-3">
						<span class="truncate font-medium">{job.title}</span>
						<Badge variant={job.status === 'failed' ? 'destructive' : 'secondary'}>
						{job.status === 'running' ? t.jobs.running : job.status === 'completed' ? t.jobs.completed : t.jobs.failed}
						</Badge>
						</div>
						{#if job.status === 'running' && job.total_bytes > 0}
						<div class="h-1.5 overflow-hidden rounded-full bg-secondary">
						<div class="h-full rounded-full bg-primary" style={`width: ${Math.min(100, Math.round((job.received_bytes / job.total_bytes) * 100))}%`}></div>
						</div>
						<span class="font-mono text-xs text-muted-foreground tabular-nums">
						{formatBytes(job.received_bytes)} / {formatBytes(job.total_bytes)}
						</span>
						{:else if job.error}
						<span class="text-xs text-destructive">{job.error}</span>
						{/if}
						</li>
						{/each}
						</ul>
						{/if}
					</section>
				</div>
			{:else}
				<section class="flex flex-col gap-4">
					<h2 class="text-base font-medium">{t.settings.sectionAbout}</h2>
					<div class="divide-y divide-border rounded-xl border border-border bg-card">
						{#each projectLinks as link (link.href)}
							<a
								href={link.href}
								target="_blank"
								rel="noopener noreferrer"
								class="flex items-center justify-between gap-4 px-4 py-3 text-sm transition-colors hover:bg-muted/40"
							>
								<span class="font-medium">{link.label}</span>
								<span class="flex min-w-0 items-center gap-1.5 font-mono text-xs text-muted-foreground">
									<span class="truncate">{link.href}</span>
									<ExternalLinkIcon class="size-3.5 shrink-0" />
								</span>
							</a>
						{/each}
					</div>
				</section>
			{/if}
		</div>
	</div>
</div>
