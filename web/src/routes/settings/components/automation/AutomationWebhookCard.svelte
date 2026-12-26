<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import { Input } from '$lib/components/ui/input';
	import { Separator } from '$lib/components/ui/separator';
	import { Switch } from '$lib/components/ui/switch';
	import { Textarea } from '$lib/components/ui/textarea';
	import * as ToggleGroup from '$lib/components/ui/toggle-group';
	import { messages } from '$lib/i18n/index.svelte';
	import { serverSettings } from '../../server-settings.svelte';

	const t = $derived(messages());
	const allWebhookEvents = ['new_episode', 'feed_error', 'download_failed'] as const;
	const webhookEventLabels: Record<(typeof allWebhookEvents)[number], string> = $derived({
		new_episode: t.settings.webhookEventNewEpisode,
		feed_error: t.settings.webhookEventFeedError,
		download_failed: t.settings.webhookEventDownloadFailed
	});
</script>

<Card.Root class="gap-0 py-0">
	<Card.Header class="px-4 py-4">
		<Card.Title>{t.settings.webhookEnabled}</Card.Title>
		<Card.Action>
			<Switch bind:checked={serverSettings.settings.webhook_enabled} />
		</Card.Action>
	</Card.Header>
	<Separator />
	<Card.Content class="divide-y divide-border py-0">
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.webhookUrl}</span>
			<div class="flex w-full items-center gap-2 sm:w-96">
				<Input
					class="flex-1"
					bind:value={serverSettings.settings.webhook_url}
					placeholder="https://ntfy.sh/your-topic"
				/>
				<Button
					type="button"
					size="sm"
					variant="outline"
					class="shrink-0"
					disabled={serverSettings.testingWebhook}
					onclick={() => void serverSettings.testWebhook()}
				>
					{t.settings.testWebhook}
				</Button>
			</div>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.webhookSecret}</span>
			<div class="flex w-full items-center gap-2 sm:w-96">
				<Input
					type="password"
					autocomplete="off"
					bind:value={serverSettings.settings.webhook_secret}
					placeholder={serverSettings.settings.webhook_secret_set
						? t.settings.secretSetPlaceholder
						: t.settings.webhookSecretOptional}
				/>
				{#if serverSettings.settings.webhook_secret_set}
					<Button
						type="button"
						size="sm"
						variant={serverSettings.webhookClearSecret ? 'destructive' : 'outline'}
						class="shrink-0"
						onclick={() => (serverSettings.webhookClearSecret = !serverSettings.webhookClearSecret)}
					>
						{t.settings.clear}
					</Button>
				{/if}
			</div>
		</div>
		<div class="flex flex-col gap-3 py-4">
			<span class="text-sm font-medium">{t.settings.webhookEvents}</span>
			<ToggleGroup.Root
				type="multiple"
				bind:value={serverSettings.settings.webhook_events}
				variant="outline"
				size="sm"
				spacing={8}
				class="flex-wrap"
				aria-label={t.settings.webhookEvents}
			>
				{#each allWebhookEvents as ev (ev)}
					<ToggleGroup.Item value={ev}>{webhookEventLabels[ev]}</ToggleGroup.Item>
				{/each}
			</ToggleGroup.Root>
		</div>
		<div class="flex flex-col gap-2 py-4">
			<span class="text-sm font-medium">{t.settings.webhookPayloadTemplate}</span>
			<span class="text-xs text-muted-foreground">{t.settings.webhookPayloadHint}</span>
			<Textarea
				rows={2}
				class="font-mono text-xs"
				bind:value={serverSettings.settings.webhook_payload_template}
				placeholder={'{"event":"{{event}}","text":"{{message}}"}'}
				aria-label={t.settings.webhookPayloadTemplate}
			/>
		</div>
		<div class="flex flex-col gap-2 py-4">
			<span class="text-sm font-medium">{t.settings.appriseUrls}</span>
			<span class="text-xs text-muted-foreground">{t.settings.appriseUrlsHint}</span>
			<Textarea
				rows={2}
				class="font-mono text-xs"
				bind:value={serverSettings.appriseUrlsText}
				placeholder="https://ntfy.sh/mion-alerts"
				aria-label={t.settings.appriseUrls}
			/>
		</div>
	</Card.Content>
</Card.Root>
