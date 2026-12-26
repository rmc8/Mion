<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import { Input } from '$lib/components/ui/input';
	import { Separator } from '$lib/components/ui/separator';
	import { Switch } from '$lib/components/ui/switch';
	import { messages } from '$lib/i18n/index.svelte';
	import { serverSettings } from '../../server-settings.svelte';

	const t = $derived(messages());
</script>

<Card.Root class="gap-0 py-0">
	<Card.Header class="px-4 py-4">
		<Card.Title>{t.settings.smtpTitle}</Card.Title>
		<Card.Action>
			<Switch bind:checked={serverSettings.settings.smtp_enabled} />
		</Card.Action>
	</Card.Header>
	<Separator />
	<Card.Content class="divide-y divide-border py-0">
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.smtpHostPort}</span>
			<div class="flex w-full items-center gap-2 sm:w-80">
				<Input
					class="flex-1"
					bind:value={serverSettings.settings.smtp_host}
					placeholder="smtp.example.com"
				/>
				<Input
					type="number"
					min="1"
					max="65535"
					class="w-24 font-mono"
					bind:value={serverSettings.settings.smtp_port}
				/>
			</div>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.smtpUsername}</span>
			<Input class="w-full sm:w-80" bind:value={serverSettings.settings.smtp_username} />
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.smtpPassword}</span>
			<div class="flex w-full items-center gap-2 sm:w-80">
				<Input
					type="password"
					autocomplete="off"
					bind:value={serverSettings.settings.smtp_password}
					placeholder={serverSettings.settings.smtp_password_set
						? t.settings.secretSetPlaceholder
						: t.settings.smtpPasswordOptional}
				/>
				{#if serverSettings.settings.smtp_password_set}
					<Button
						type="button"
						size="sm"
						variant={serverSettings.smtpClearPassword ? 'destructive' : 'outline'}
						class="shrink-0"
						onclick={() => (serverSettings.smtpClearPassword = !serverSettings.smtpClearPassword)}
					>
						{t.settings.clear}
					</Button>
				{/if}
			</div>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.fromAddress}</span>
			<Input
				class="w-full sm:w-80"
				bind:value={serverSettings.settings.smtp_from}
				placeholder="mion@example.com"
			/>
		</div>
		<div class="flex flex-col gap-3 py-4 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">{t.settings.publicAppUrl}</span>
			<Input
				class="w-full sm:w-80"
				bind:value={serverSettings.settings.app_public_url}
				placeholder="https://mion.example.com"
			/>
		</div>
	</Card.Content>
	<Card.Footer class="justify-end">
		<Button
			type="button"
			size="sm"
			variant="outline"
			disabled={serverSettings.testingSmtp}
			onclick={() => void serverSettings.testSmtp()}
		>
			{t.settings.testSmtp}
		</Button>
	</Card.Footer>
</Card.Root>
