<script lang="ts">
	import { Input } from '$lib/components/ui/input';
	import { Switch } from '$lib/components/ui/switch';
	import { messages } from '$lib/i18n/index.svelte';
	import { serverSettings } from '../../server-settings.svelte';

	const t = $derived(messages());
</script>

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
				bind:value={serverSettings.settings.refresh_interval_minutes}
			/>
		</div>
		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.autoCleanupDays}</span>
			<Input
				type="number"
				min="0"
				max="3650"
				class="w-full font-mono tabular-nums sm:w-32"
				bind:value={serverSettings.settings.auto_cleanup_days}
			/>
		</div>
		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.keepLatest}</span>
			<Input
				type="number"
				min="0"
				max="500"
				class="w-full font-mono tabular-nums sm:w-32"
				bind:value={serverSettings.settings.keep_latest_per_podcast}
			/>
		</div>
		<div class="flex items-center justify-between gap-4 px-4 py-3">
			<span class="text-sm font-medium">{t.settings.deleteAfterPlayed}</span>
			<Switch bind:checked={serverSettings.settings.delete_after_played} />
		</div>
		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.excludeKeywords}</span>
			<Input
				class="w-full sm:w-80"
				bind:value={serverSettings.settings.exclude_keywords}
				placeholder="trailer, 予告, 広告"
			/>
		</div>
		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<div class="flex flex-col gap-0.5">
				<span class="text-sm font-medium">{t.settings.downloadFilenameTemplate}</span>
				<span class="font-mono text-xs text-muted-foreground">
					{'{podcast} {episode} {episode_id} {date} {year}'}
				</span>
			</div>
			<Input
				class="w-full font-mono sm:w-80"
				bind:value={serverSettings.settings.download_filename_template}
				placeholder={'ep-{episode_id}'}
			/>
		</div>
	</div>
</div>
