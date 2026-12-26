<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Switch } from '$lib/components/ui/switch';
	import { serverSettings } from '../../server-settings.svelte';
</script>

<div class="rounded-xl border border-border bg-card">
	<div class="flex items-center justify-between border-b border-border px-4 py-3">
		<h3 class="text-sm font-medium">SMTP Email (Password Reset &amp; Alerts)</h3>
		<Switch bind:checked={serverSettings.settings.smtp_enabled} />
	</div>
	<div class="divide-y divide-border">
		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">SMTP Host / Port</span>
			<div class="flex w-full items-center gap-2 sm:w-80">
				<Input class="flex-1" bind:value={serverSettings.settings.smtp_host} placeholder="smtp.example.com" />
				<Input
					type="number"
					min="1"
					max="65535"
					class="w-24 font-mono"
					bind:value={serverSettings.settings.smtp_port}
				/>
			</div>
		</div>
		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">SMTP Username</span>
			<Input class="w-full sm:w-80" bind:value={serverSettings.settings.smtp_username} />
		</div>
		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">SMTP Password</span>
			<div class="flex w-full items-center gap-2 sm:w-80">
				<Input
					type="password"
					autocomplete="off"
					bind:value={serverSettings.settings.smtp_password}
					placeholder={serverSettings.settings.smtp_password_set
						? '•••••••• (set)'
						: 'Optional SMTP password'}
				/>
				{#if serverSettings.settings.smtp_password_set}
					<Button
						type="button"
						variant={serverSettings.smtpClearPassword ? 'destructive' : 'outline'}
						class="shrink-0"
						onclick={() => (serverSettings.smtpClearPassword = !serverSettings.smtpClearPassword)}
					>
						Clear
					</Button>
				{/if}
			</div>
		</div>
		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">From Address</span>
			<Input
				class="w-full sm:w-80"
				bind:value={serverSettings.settings.smtp_from}
				placeholder="mion@example.com"
			/>
		</div>
		<div class="flex flex-col gap-3 px-4 py-3 sm:flex-row sm:items-center sm:justify-between sm:gap-6">
			<span class="text-sm font-medium">Public App URL</span>
			<Input
				class="w-full sm:w-80"
				bind:value={serverSettings.settings.app_public_url}
				placeholder="https://mion.example.com"
			/>
		</div>
	</div>
	<div class="flex justify-end border-t border-border px-4 py-3">
		<Button
			type="button"
			variant="outline"
			disabled={serverSettings.testingSmtp}
			onclick={() => void serverSettings.testSmtp()}
		>
			Test SMTP
		</Button>
	</div>
</div>
