<script lang="ts">
	import type { PodcastSetting } from '$lib/api/client.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as Field from '$lib/components/ui/field';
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

<form class="max-w-lg" onsubmit={onSave}>
	<Field.FieldGroup class="gap-0 divide-y divide-border border-y border-border">
		<Field.Field orientation="responsive" class="py-3.5">
			<Field.FieldLabel for="ps-speed">{t.settings.playbackSpeed}</Field.FieldLabel>
			<Input
				id="ps-speed"
				type="number"
				step="0.05"
				min="0.5"
				max="3"
				class="w-24 font-mono tabular-nums"
				bind:value={setting.playback_speed}
			/>
		</Field.Field>

		<Field.Field orientation="responsive" class="py-3.5">
			<Field.FieldLabel for="ps-intro">{t.podcasts.skipIntro}</Field.FieldLabel>
			<Input
				id="ps-intro"
				type="number"
				min="0"
				class="w-24 font-mono tabular-nums"
				bind:value={setting.skip_intro_seconds}
			/>
		</Field.Field>

		<Field.Field orientation="responsive" class="py-3.5">
			<Field.FieldLabel for="ps-outro">{t.podcasts.skipOutro}</Field.FieldLabel>
			<Input
				id="ps-outro"
				type="number"
				min="0"
				class="w-24 font-mono tabular-nums"
				bind:value={setting.skip_outro_seconds}
			/>
		</Field.Field>

		<Field.Field orientation="responsive" class="py-3.5">
			<Field.FieldLabel for="ps-rewind">{t.podcasts.resumeRewind}</Field.FieldLabel>
			<Input
				id="ps-rewind"
				type="number"
				min="0"
				max="60"
				class="w-24 font-mono tabular-nums"
				bind:value={setting.resume_rewind_seconds}
			/>
		</Field.Field>

		<Field.Field orientation="responsive" class="py-3.5">
			<Field.FieldLabel for="ps-queue">{t.podcasts.autoQueue}</Field.FieldLabel>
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
		</Field.Field>

		<Field.Field orientation="responsive" class="py-3.5">
			<Field.Content>
				<Field.FieldLabel for="ps-dl">{t.podcasts.autoDownload}</Field.FieldLabel>
				<Field.Description class="text-xs">{t.podcasts.autoDownloadHint}</Field.Description>
			</Field.Content>
			<Switch id="ps-dl" bind:checked={setting.auto_download} />
		</Field.Field>

		<Field.Field orientation="responsive" class="py-3.5">
			<Field.Content>
				<Field.FieldLabel for="ps-keep">{t.podcasts.autoDownloadLimit}</Field.FieldLabel>
				<Field.Description class="text-xs">{t.podcasts.autoDownloadLimitHint}</Field.Description>
			</Field.Content>
			<Input
				id="ps-keep"
				type="number"
				min="1"
				max="3"
				class="w-24 font-mono tabular-nums"
				bind:value={setting.keep_latest}
			/>
		</Field.Field>

		<Field.Field orientation="responsive" class="py-3.5">
			<Field.Content>
				<Field.FieldLabel for="ps-min">{t.podcasts.autoDownloadMinDuration}</Field.FieldLabel>
				<Field.Description class="text-xs">{t.podcasts.autoDownloadDurationHint}</Field.Description>
			</Field.Content>
			<div class="flex items-center gap-2">
				<Input
					id="ps-min"
					type="number"
					min="0"
					aria-label={t.podcasts.autoDownloadMinDuration}
					class="w-24 font-mono tabular-nums"
					bind:value={setting.min_duration_seconds}
				/>
				<span class="text-muted-foreground">–</span>
				<Input
					id="ps-max"
					type="number"
					min="0"
					aria-label={t.podcasts.autoDownloadMaxDuration}
					class="w-24 font-mono tabular-nums"
					bind:value={setting.max_duration_seconds}
				/>
			</div>
		</Field.Field>

		<Field.Field class="py-3.5">
			<Field.FieldLabel for="ps-exclude">{t.podcasts.autoDownloadExcludeKeywords}</Field.FieldLabel>
			<Input
				id="ps-exclude"
				placeholder={t.podcasts.excludeKeywordsPlaceholder}
				bind:value={setting.exclude_keywords}
			/>
		</Field.Field>

		<Field.Field orientation="responsive" class="py-3.5">
			<Field.Content>
				<Field.FieldLabel for="ps-clean">{t.podcasts.autoDownloadCleanupDays}</Field.FieldLabel>
				<Field.Description class="text-xs">{t.podcasts.autoDownloadCleanupDaysHint}</Field.Description>
			</Field.Content>
			<Input
				id="ps-clean"
				type="number"
				min="0"
				class="w-24 font-mono tabular-nums"
				bind:value={setting.auto_cleanup_days}
			/>
		</Field.Field>
	</Field.FieldGroup>

	<div class="flex items-center gap-3 py-4">
		<Button type="submit" size="sm">{t.common.save}</Button>
		{#if savedNotice}
			<span class="text-xs text-muted-foreground">{t.podcasts.saved}</span>
		{/if}
	</div>
</form>
