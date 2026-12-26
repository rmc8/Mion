<script lang="ts">
	import { Input } from '$lib/components/ui/input';
	import * as Card from '$lib/components/ui/card';
	import * as Field from '$lib/components/ui/field';
	import { Separator } from '$lib/components/ui/separator';
	import { Switch } from '$lib/components/ui/switch';
	import { messages } from '$lib/i18n/index.svelte';
	import { serverSettings } from '../../server-settings.svelte';

	const t = $derived(messages());
</script>

<Card.Root class="gap-0 py-0">
	<Card.Header class="gap-1 px-4 py-4">
		<Card.Title>{t.settings.maintenance}</Card.Title>
		<Card.Description class="text-xs leading-relaxed">
			{t.settings.maintenanceDescription}
		</Card.Description>
	</Card.Header>
	<Separator />
	<Card.Content class="py-0">
		<Field.FieldGroup class="gap-0 divide-y divide-border">
			<Field.Field orientation="responsive" class="py-4">
				<Field.Content>
					<Field.FieldLabel for="set-refresh-interval">{t.settings.refreshInterval}</Field.FieldLabel>
					<Field.Description class="text-xs">{t.settings.refreshIntervalHint}</Field.Description>
				</Field.Content>
				<Input
					id="set-refresh-interval"
					type="number"
					min="15"
					max="1440"
					class="w-full font-mono tabular-nums sm:w-32"
					bind:value={serverSettings.settings.refresh_interval_minutes}
				/>
			</Field.Field>
			<Field.Field orientation="responsive" class="py-4">
				<Field.Content>
					<Field.FieldLabel for="set-auto-cleanup">{t.settings.autoCleanupDays}</Field.FieldLabel>
					<Field.Description class="text-xs">{t.settings.autoCleanupDaysHint}</Field.Description>
				</Field.Content>
				<Input
					id="set-auto-cleanup"
					type="number"
					min="0"
					max="3650"
					class="w-full font-mono tabular-nums sm:w-32"
					bind:value={serverSettings.settings.auto_cleanup_days}
				/>
			</Field.Field>
			<Field.Field orientation="responsive" class="py-4">
				<Field.Content>
					<Field.FieldLabel for="set-keep-latest">{t.settings.keepLatest}</Field.FieldLabel>
					<Field.Description class="text-xs">{t.settings.keepLatestHint}</Field.Description>
				</Field.Content>
				<Input
					id="set-keep-latest"
					type="number"
					min="0"
					max="500"
					class="w-full font-mono tabular-nums sm:w-32"
					bind:value={serverSettings.settings.keep_latest_per_podcast}
				/>
			</Field.Field>
			<Field.Field orientation="responsive" class="py-4">
				<Field.Content>
					<Field.FieldLabel for="set-delete-played">{t.settings.deleteAfterPlayed}</Field.FieldLabel>
					<Field.Description class="text-xs">{t.settings.deleteAfterPlayedHint}</Field.Description>
				</Field.Content>
				<Switch id="set-delete-played" bind:checked={serverSettings.settings.delete_after_played} />
			</Field.Field>
			<Field.Field orientation="responsive" class="py-4">
				<Field.Content>
					<Field.FieldLabel for="set-exclude-keywords">{t.settings.excludeKeywords}</Field.FieldLabel>
					<Field.Description class="text-xs">{t.settings.excludeKeywordsHint}</Field.Description>
				</Field.Content>
				<Input
					id="set-exclude-keywords"
					class="w-full sm:w-80"
					bind:value={serverSettings.settings.exclude_keywords}
					placeholder={t.settings.excludeKeywordsPlaceholder}
				/>
			</Field.Field>
			<Field.Field orientation="responsive" class="py-4">
				<Field.Content>
					<Field.FieldLabel for="set-filename-template">
						{t.settings.downloadFilenameTemplate}
					</Field.FieldLabel>
					<Field.Description class="text-xs">
						{t.settings.downloadFilenameTemplateHint}
					</Field.Description>
				</Field.Content>
				<Input
					id="set-filename-template"
					class="w-full font-mono sm:w-80"
					bind:value={serverSettings.settings.download_filename_template}
					placeholder={'ep-{episode_id}'}
				/>
			</Field.Field>
		</Field.FieldGroup>
	</Card.Content>
</Card.Root>
