<script lang="ts">
	import { Input } from '$lib/components/ui/input';
	import * as Card from '$lib/components/ui/card';
	import { Separator } from '$lib/components/ui/separator';
	import { Switch } from '$lib/components/ui/switch';
	import { messages } from '$lib/i18n/index.svelte';
	import { serverSettings } from '../../server-settings.svelte';

	const t = $derived(messages());
</script>

<Card.Root class="gap-0 py-0">
	<Card.Header class="px-4 py-4">
		<Card.Title>{t.settings.maintenance}</Card.Title>
	</Card.Header>
	<Separator />
	<Card.Content class="divide-y divide-border py-0">
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.refreshInterval}</span>
			<Input
				type="number"
				min="15"
				max="1440"
				class="w-full font-mono tabular-nums sm:w-32"
				bind:value={serverSettings.settings.refresh_interval_minutes}
			/>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.autoCleanupDays}</span>
			<Input
				type="number"
				min="0"
				max="3650"
				class="w-full font-mono tabular-nums sm:w-32"
				bind:value={serverSettings.settings.auto_cleanup_days}
			/>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.keepLatest}</span>
			<Input
				type="number"
				min="0"
				max="500"
				class="w-full font-mono tabular-nums sm:w-32"
				bind:value={serverSettings.settings.keep_latest_per_podcast}
			/>
		</div>
		<div class="flex items-center justify-between gap-4 py-4">
			<span class="text-sm font-medium">{t.settings.deleteAfterPlayed}</span>
			<Switch bind:checked={serverSettings.settings.delete_after_played} />
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.excludeKeywords}</span>
			<Input
				class="w-full sm:w-80"
				bind:value={serverSettings.settings.exclude_keywords}
				placeholder={t.settings.excludeKeywordsPlaceholder}
			/>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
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
	</Card.Content>
</Card.Root>
