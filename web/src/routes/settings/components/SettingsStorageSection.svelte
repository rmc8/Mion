<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import { messages } from '$lib/i18n/index.svelte';
	import { withBase } from '$lib/api/base';
	import type { DownloadJob, StorageUsage } from '$lib/api/client.svelte';
	import { formatBytes } from '$lib/utils/format';
	import SettingsJobsCard from './SettingsJobsCard.svelte';

	interface SystemInfoSummary {
		version: string;
		db_bytes: number;
		db_available: boolean;
		podcast_count: number;
		episode_count: number;
		failed_feeds: number;
	}

	let {
		isAdmin,
		opmlBusy,
		feedBusy,
		feedUrl,
		feedError,
		maintenanceBusy,
		systemInfo,
		storage,
		downloadJobs,
		onImportOpml,
		onExportOpml,
		onGenerateFeedUrl,
		onRunMaintenance,
		onDownloadBackup
	}: {
		isAdmin: boolean;
		opmlBusy: boolean;
		feedBusy: boolean;
		feedUrl: string | null;
		feedError: string | null;
		maintenanceBusy: boolean;
		systemInfo: SystemInfoSummary | null;
		storage: StorageUsage | null;
		downloadJobs: DownloadJob[];
		onImportOpml: (event: Event) => void | Promise<void>;
		onExportOpml: () => void | Promise<void>;
		onGenerateFeedUrl: () => void | Promise<void>;
		onRunMaintenance: () => void | Promise<void>;
		onDownloadBackup: () => void | Promise<void>;
	} = $props();

	const t = $derived(messages());
	let opmlInputEl = $state<HTMLInputElement | null>(null);
</script>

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
					onchange={(e) => void onImportOpml(e)}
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
					onclick={() => void onExportOpml()}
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
					onclick={() => void onGenerateFeedUrl()}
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
					onclick={() => void onRunMaintenance()}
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
						<Button variant="outline" size="sm" onclick={() => void onDownloadBackup()}>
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

	<SettingsJobsCard
		jobs={downloadJobs}
		title={t.jobs.title}
		emptyLabel={t.jobs.empty}
		runningLabel={t.jobs.running}
		completedLabel={t.jobs.completed}
		failedLabel={t.jobs.failed}
	/>
</div>
