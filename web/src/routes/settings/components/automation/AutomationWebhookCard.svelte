<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Switch } from '$lib/components/ui/switch';
	import { messages } from '$lib/i18n/index.svelte';
	import { serverSettings } from '../../server-settings.svelte';

	const t = $derived(messages());
	const allWebhookEvents = ['new_episode', 'feed_error', 'download_failed'] as const;

	function toggleWebhookEvent(eventName: string) {
		const events = serverSettings.settings.webhook_events;
		serverSettings.settings.webhook_events = events.includes(eventName)
			? events.filter((event) => event !== eventName)
			: [...events, eventName];
	}
</script>

<div class="divide-y divide-border rounded-xl border border-border bg-card">
	<div class="flex items-center justify-between gap-4 px-4 py-3">
		<span class="text-sm font-medium">{t.settings.webhookEnabled}</span>
		<Switch bind:checked={serverSettings.settings.webhook_enabled} />
	</div>
	<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
		<span class="text-sm font-medium">{t.settings.webhookUrl}</span>
		<div class="flex w-full items-center gap-2 sm:w-96">
			<Input
				class="flex-1"
				bind:value={serverSettings.settings.webhook_url}
				placeholder="https://ntfy.sh/your-topic"
			/>
			<Button
				type="button"
				variant="outline"
				class="shrink-0"
				disabled={serverSettings.testingWebhook}
				onclick={() => void serverSettings.testWebhook()}
			>
				{t.settings.testWebhook}
			</Button>
		</div>
	</div>
	<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
		<span class="text-sm font-medium">Webhook Secret (HMAC-SHA256)</span>
		<div class="flex w-full items-center gap-2 sm:w-96">
			<Input
				type="password"
				autocomplete="off"
				bind:value={serverSettings.settings.webhook_secret}
				placeholder={serverSettings.settings.webhook_secret_set
					? '•••••••• (set)'
					: 'Optional signing secret'}
			/>
			{#if serverSettings.settings.webhook_secret_set}
				<Button
					type="button"
					variant={serverSettings.webhookClearSecret ? 'destructive' : 'outline'}
					class="shrink-0"
					onclick={() => (serverSettings.webhookClearSecret = !serverSettings.webhookClearSecret)}
				>
					Clear
				</Button>
			{/if}
		</div>
	</div>
	<div class="flex flex-col gap-2 px-4 py-3">
		<span class="text-sm font-medium">Webhook Events</span>
		<div class="flex flex-wrap gap-3 text-xs">
			{#each allWebhookEvents as ev (ev)}
				<label class="flex items-center gap-1.5">
					<input
						type="checkbox"
						checked={serverSettings.settings.webhook_events.includes(ev)}
						onchange={() => toggleWebhookEvent(ev)}
					/>
					<span class="font-mono">{ev}</span>
				</label>
			{/each}
		</div>
	</div>
	<div class="flex flex-col gap-1.5 px-4 py-3">
		<span class="text-sm font-medium">Webhook Payload Template</span>
		<span class="font-mono text-[11px] text-muted-foreground">
			{'Optional JSON/text template using {{event}}, {{message}}, {{timestamp}}, {{source}}'}
		</span>
		<textarea
			rows="2"
			class="w-full rounded-md border border-input bg-background px-3 py-2 font-mono text-xs"
			bind:value={serverSettings.settings.webhook_payload_template}
			placeholder={'{"event":"{{event}}","text":"{{message}}"}'}
		></textarea>
	</div>
	<div class="flex flex-col gap-1.5 px-4 py-3">
		<span class="text-sm font-medium">Apprise / Additional Webhook URLs</span>
		<span class="text-[11px] text-muted-foreground">
			One URL per line (Discord, Slack, ntfy, Gotify, Telegram).
		</span>
		<textarea
			rows="2"
			class="w-full rounded-md border border-input bg-background px-3 py-2 font-mono text-xs"
			bind:value={serverSettings.appriseUrlsText}
			placeholder="https://ntfy.sh/mion-alerts"
		></textarea>
	</div>
</div>
