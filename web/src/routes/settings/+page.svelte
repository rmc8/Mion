<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { toast } from 'svelte-sonner';
	import * as Select from '$lib/components/ui/select';
	import { messages, translateError } from '$lib/i18n/index.svelte';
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
		setAuthToken,
		usesApiKeyHeader,
		type DownloadJob,
		type SemanticStatus,
		type StorageUsage,
		type User
	} from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import SettingsAboutSection from './components/SettingsAboutSection.svelte';
	import SettingsAccountSection from './components/SettingsAccountSection.svelte';
	import SettingsAutomationSection from './components/SettingsAutomationSection.svelte';
	import SettingsGeneralSection from './components/SettingsGeneralSection.svelte';
	import SettingsNotificationsSection from './components/SettingsNotificationsSection.svelte';
	import SettingsPlaybackSection from './components/SettingsPlaybackSection.svelte';
	import SettingsStorageSection from './components/SettingsStorageSection.svelte';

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

	const t = $derived(messages());
	const isAdmin = $derived(authStore.user?.role === 'admin');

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
	let storage = $state<StorageUsage | null>(null);
	let downloadJobs = $state.raw<DownloadJob[]>([]);
	let opmlBusy = $state(false);
	let maintenanceBusy = $state(false);
	let opmlInputEl = $state<HTMLInputElement | null>(null);
	let feedBusy = $state(false);
	let feedUrl = $state<string | null>(null);
	let feedError = $state<string | null>(null);
	let semanticStatus = $state<SemanticStatus | null>(null);
	let semanticBusy = $state(false);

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

	const embeddingProviders = [
		'openai',
		'openrouter',
		'mistral',
		'together',
		'fireworks',
		'voyage',
		'jina',
		'openai_compatible',
		'opencodego',
		'bifrost',
		'ollama'
	];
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

	async function loadAccountData() {
		if (!authStore.token) return;
		try {
			storage = await apiRequest<StorageUsage>('/api/v1/storage/usage');
		} catch {
			// ignore transient errors
		}

		if (authStore.user?.role === 'admin') {
			try {
				const [srv, sys] = await Promise.all([
					apiRequest<ServerSettings>('/api/v1/settings/server'),
					apiRequest<SystemInfo>('/api/v1/system/info')
				]);
				serverSettings = srv;
				systemInfo = sys;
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
		storage = null;
		systemInfo = null;
		activeSection = 'general';
		await goto(withBase('/'));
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
				<div class="flex flex-col gap-4">
					<SettingsGeneralSection />
					<SettingsNotificationsSection />
				</div>
			{:else if activeSection === 'playback'}
				<SettingsPlaybackSection />
			{:else if activeSection === 'account' && authStore.token}
				<SettingsAccountSection onSignOut={signOut} />
			{:else if activeSection === 'automation' && authStore.token && isAdmin}
				<SettingsAutomationSection
					bind:serverSettings
					bind:transcriptionClearKey
					bind:embeddingClearKey
					bind:ragClearKey
					{transcriptionProviders}
					{embeddingProviders}
					{semanticStatus}
					{testingWebhook}
					{testingTranscription}
					{testingEmbedding}
					{semanticBusy}
					{savingServer}
					onSave={saveServerSettings}
					onTestWebhook={testWebhook}
					onTestTranscription={testTranscription}
					onTestEmbedding={testEmbedding}
					onReindexSemantic={reindexSemantic}
				/>
			{:else if activeSection === 'data' && authStore.token}
				<SettingsStorageSection
					{isAdmin}
					{opmlBusy}
					{feedBusy}
					{feedUrl}
					{feedError}
					{maintenanceBusy}
					{systemInfo}
					{storage}
					{downloadJobs}
					onImportOpml={importOpml}
					onExportOpml={exportOpml}
					onGenerateFeedUrl={generateFeedUrl}
					onRunMaintenance={runMaintenance}
					onDownloadBackup={downloadBackup}
				/>
			{:else}
				<SettingsAboutSection title={t.settings.sectionAbout} links={projectLinks} />
			{/if}
		</div>
	</div>
</div>
