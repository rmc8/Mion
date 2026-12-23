<script lang="ts">
	import type { PodcastSetting } from '$lib/api/client.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Label } from '$lib/components/ui/label';
	import * as Select from '$lib/components/ui/select';
	import { Switch } from '$lib/components/ui/switch';
	import { messages } from '$lib/i18n/index.svelte';

	let {
		setting = $bindable(),
		autoQueueOptions,
		autoQueueLabel,
		savedNotice,
		onSave
	}: {
		setting: PodcastSetting;
		autoQueueOptions: readonly { value: string; label: string }[];
		autoQueueLabel: string;
		savedNotice: boolean;
		onSave: (event: SubmitEvent) => void | Promise<void>;
	} = $props();

	const t = $derived(messages());
</script>

<form class="flex max-w-lg flex-col divide-y divide-border border-y border-border" onsubmit={onSave}>
	<div class="flex items-center justify-between gap-4 py-3.5">
		<Label for="ps-speed">{t.settings.playbackSpeed}</Label>
		<Input
			id="ps-speed"
			type="number"
			step="0.05"
			min="0.5"
			max="3"
			class="w-24 font-mono tabular-nums"
			bind:value={setting.playback_speed}
		/>
	</div>

	<div class="flex items-center justify-between gap-4 py-3.5">
		<Label for="ps-intro">{t.podcasts.skipIntro}</Label>
		<Input
			id="ps-intro"
			type="number"
			min="0"
			class="w-24 font-mono tabular-nums"
			bind:value={setting.skip_intro_seconds}
		/>
	</div>

	<div class="flex items-center justify-between gap-4 py-3.5">
		<Label for="ps-outro">{t.podcasts.skipOutro}</Label>
		<Input
			id="ps-outro"
			type="number"
			min="0"
			class="w-24 font-mono tabular-nums"
			bind:value={setting.skip_outro_seconds}
		/>
	</div>

	<div class="flex items-center justify-between gap-4 py-3.5">
		<Label for="ps-rewind">{t.podcasts.resumeRewind}</Label>
		<Input
			id="ps-rewind"
			type="number"
			min="0"
			max="60"
			class="w-24 font-mono tabular-nums"
			bind:value={setting.resume_rewind_seconds}
		/>
	</div>

	<div class="flex items-center justify-between gap-4 py-3.5">
		<Label for="ps-queue">{t.podcasts.autoQueue}</Label>
		<Select.Root
			type="single"
			value={setting.auto_queue_mode}
			onValueChange={(value) => {
				setting.auto_queue_mode = value as typeof setting.auto_queue_mode;
			}}
		>
			<Select.Trigger id="ps-queue" class="w-40">
				{autoQueueLabel}
			</Select.Trigger>
			<Select.Content>
				<Select.Group>
					{#each autoQueueOptions as opt (opt.value)}
						<Select.Item value={opt.value} label={opt.label} />
					{/each}
				</Select.Group>
			</Select.Content>
		</Select.Root>
	</div>

	<div class="flex items-center justify-between gap-4 py-3.5">
		<Label for="ps-dl">{t.podcasts.autoDownload}</Label>
		<Switch id="ps-dl" bind:checked={setting.auto_download} />
	</div>

	<div class="flex items-center justify-between gap-4 py-3.5">
		<Label for="ps-keep">{t.podcasts.keepLatest}</Label>
		<Input
			id="ps-keep"
			type="number"
			min="1"
			max="50"
			class="w-24 font-mono tabular-nums"
			bind:value={setting.keep_latest}
		/>
	</div>

	<div class="flex items-center justify-between gap-4 py-3.5">
		<Label for="ps-min">{t.podcasts.minDuration}</Label>
		<Input
			id="ps-min"
			type="number"
			min="0"
			class="w-28 font-mono tabular-nums"
			bind:value={setting.min_duration_seconds}
		/>
	</div>

	<div class="flex items-center justify-between gap-4 py-3.5">
		<Label for="ps-max">{t.podcasts.maxDuration}</Label>
		<Input
			id="ps-max"
			type="number"
			min="0"
			class="w-28 font-mono tabular-nums"
			bind:value={setting.max_duration_seconds}
		/>
	</div>

	<div class="flex items-center justify-between gap-4 py-3.5">
		<Label for="ps-clean">{t.podcasts.autoCleanupDays}</Label>
		<Input
			id="ps-clean"
			type="number"
			min="0"
			class="w-24 font-mono tabular-nums"
			bind:value={setting.auto_cleanup_days}
		/>
	</div>

	<div class="flex flex-col gap-2 py-3.5">
		<Label for="ps-exclude">{t.podcasts.excludeKeywords}</Label>
		<Input
			id="ps-exclude"
			placeholder={t.podcasts.excludeKeywordsPlaceholder}
			bind:value={setting.exclude_keywords}
		/>
	</div>

	<div class="flex items-center gap-3 py-4">
		<Button type="submit" size="sm">{t.common.save}</Button>
		{#if savedNotice}
			<span class="text-xs text-muted-foreground">{t.podcasts.saved}</span>
		{/if}
	</div>
</form>
