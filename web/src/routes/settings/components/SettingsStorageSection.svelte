<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { withBase } from '$lib/api/base';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		usesApiKeyHeader,
		type DownloadJob,
		type StorageUsage
	} from '$lib/api/client.svelte';
	import { formatBytes } from '$lib/utils/format';
	import { onSync } from '$lib/realtime.svelte';
	import SettingsJobsCard from './SettingsJobsCard.svelte';

	interface SystemInfoSummary {
		version: string;
		db_bytes: number;
		db_available: boolean;
		podcast_count: number;
		episode_count: number;
		failed_feeds: number;
	}

	const t = $derived(messages());
	const isAdmin = $derived(authStore.user?.role === 'admin');

	let storage = $state<StorageUsage | null>(null);
	let downloadJobs = $state.raw<DownloadJob[]>([]);
	let systemInfo = $state<SystemInfoSummary | null>(null);
	let opmlBusy = $state(false);
	let maintenanceBusy = $state(false);
	let opmlInputEl = $state<HTMLInputElement | null>(null);
	let feedBusy = $state(false);
	let feedUrl = $state<string | null>(null);
	let feedError = $state<string | null>(null);

	async function loadStorage() {
		if (!authStore.token) return;
		try {
			storage = await apiRequest<StorageUsage>('/api/v1/storage/usage');
		} catch {
			// ignore transient errors
		}
	}

	async function loadSystemInfo() {
		if (!authStore.token || !isAdmin) return;
		try {
			systemInfo = await apiRequest<SystemInfoSummary>('/api/v1/system/info');
		} catch {
			// ignore when unauthorized or offline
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

	async function cancelJob(job: DownloadJob) {
		try {
			await apiRequest(`/api/v1/jobs/${job.id}/cancel`, { method: 'POST' });
			await loadJobs();
		} catch {
			// ignore transient errors
		}
	}

	async function clearJobs() {
		try {
			await apiRequest('/api/v1/jobs', { method: 'DELETE' });
			await loadJobs();
		} catch {
			// ignore transient errors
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
			toast(
				`${t.settings.opmlImported}: +${res.imported} / ${t.settings.opmlSummarySkipped} ${res.skipped} / ${t.settings.opmlSummaryErrors} ${res.failed}`
			);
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
				`${t.settings.maintenanceDone}: ${res.refreshed_podcasts} ${t.settings.maintenanceShows} / +${res.new_episodes} ${t.settings.maintenanceNewEpisodes} / ${res.downloaded} ${t.settings.maintenanceDownloads} / ${res.cleaned_up} ${t.settings.maintenanceCleaned}`
			);
			await Promise.all([loadStorage(), loadSystemInfo()]);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			maintenanceBusy = false;
		}
	}

	$effect(() => {
		if (isAdmin) void loadSystemInfo();
	});

	onMount(() => {
		void loadStorage();
		void loadJobs();
		const stopJobsSync = onSync((kind) => {
			if (kind === 'jobs') void loadJobs();
		});
		const timer = setInterval(() => {
			if (downloadJobs.some((job) => job.status === 'running')) void loadJobs();
		}, 3000);
		return () => {
			clearInterval(timer);
			stopJobsSync();
		};
	});
</script>

<div class="flex flex-col gap-4">
	<h2 class="text-base font-medium">{t.settings.sectionStorage}</h2>

	<Card.Root class="gap-0 divide-y divide-border py-0">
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
	</Card.Root>

	{#if storage}
		<Card.Root class="gap-0 py-0">
			<Card.Header class="flex-row items-baseline justify-between border-b px-4 py-3">
				<Card.Title class="text-sm">{t.settings.storage}</Card.Title>
				<Card.Action class="font-mono text-xs text-muted-foreground tabular-nums">
					{t.settings.totalUsed}: {formatBytes(storage.total_bytes)}
				</Card.Action>
			</Card.Header>
			<Card.Content class="p-0">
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
			</Card.Content>
		</Card.Root>
	{/if}

	<SettingsJobsCard
		jobs={downloadJobs}
		title={t.jobs.title}
		emptyLabel={t.jobs.empty}
		runningLabel={t.jobs.running}
		completedLabel={t.jobs.completed}
		failedLabel={t.jobs.failed}
		onCancel={(job) => void cancelJob(job)}
		onClear={() => void clearJobs()}
	/>
</div>
