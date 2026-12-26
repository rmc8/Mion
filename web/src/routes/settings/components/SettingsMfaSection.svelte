<script lang="ts">
	import { onMount } from 'svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as Alert from '$lib/components/ui/alert';
	import * as Field from '$lib/components/ui/field';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, authStore } from '$lib/api/client.svelte';
	import SettingsConfirmDialog from './SettingsConfirmDialog.svelte';

	const t = $derived(messages());
	let mfaEnabled = $state(false);
	let mfaSetupSecret = $state<string | null>(null);
	let mfaCodeInput = $state('');
	let mfaRecoveryCodes = $state<string[] | null>(null);
	let mfaDisablePassword = $state('');
	let mfaBusy = $state(false);
	let mfaError = $state<string | null>(null);
	let confirmDisableOpen = $state(false);

	async function loadMfa() {
		if (!authStore.token) return;
		try {
			const res = await apiRequest<{ enabled: boolean }>('/api/v1/auth/mfa');
			mfaEnabled = res.enabled;
		} catch {
			// ignore transient errors
		}
	}

	async function startMfaSetup() {
		mfaBusy = true;
		mfaError = null;
		try {
			const res = await apiRequest<{ secret: string }>('/api/v1/auth/mfa/setup', { method: 'POST' });
			mfaSetupSecret = res.secret;
		} catch (err) {
			mfaError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			mfaBusy = false;
		}
	}

	async function enableMfa(event: SubmitEvent) {
		event.preventDefault();
		mfaBusy = true;
		mfaError = null;
		try {
			const res = await apiRequest<{ enabled: boolean; recovery_codes: string[] }>(
				'/api/v1/auth/mfa/enable',
				{ method: 'POST', body: JSON.stringify({ code: mfaCodeInput }) }
			);
			mfaEnabled = res.enabled;
			mfaRecoveryCodes = res.recovery_codes;
			mfaSetupSecret = null;
			mfaCodeInput = '';
		} catch (err) {
			mfaError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			mfaBusy = false;
		}
	}

	async function confirmDisableMfa() {
		mfaBusy = true;
		mfaError = null;
		try {
			await apiRequest('/api/v1/auth/mfa/disable', {
				method: 'POST',
				body: JSON.stringify({ password: mfaDisablePassword })
			});
			mfaEnabled = false;
			mfaDisablePassword = '';
			mfaRecoveryCodes = null;
		} catch (err) {
			mfaError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			mfaBusy = false;
			confirmDisableOpen = false;
		}
	}

	onMount(() => {
		void loadMfa();
	});
</script>

<div class="flex flex-col gap-3 px-4 py-4">
	<div class="flex flex-col gap-0.5">
		<span class="text-sm font-medium">{t.settings.mfa}</span>
		<span class="text-xs text-muted-foreground">{t.settings.mfaDescription}</span>
	</div>
	{#if mfaEnabled}
		<p class="text-sm">{t.settings.mfaEnabled}</p>
		<form
			onsubmit={(event) => {
				event.preventDefault();
				confirmDisableOpen = true;
			}}
		>
			<Field.FieldGroup class="max-w-md">
				<Field.Field orientation="responsive" class="gap-2">
					<Field.FieldLabel for="mfa-disable-password" class="sr-only">
						{t.settings.mfaDisablePassword}
					</Field.FieldLabel>
					<Input
						id="mfa-disable-password"
						type="password"
						autocomplete="current-password"
						bind:value={mfaDisablePassword}
						placeholder={t.settings.mfaDisablePassword}
						required
					/>
					<Button type="submit" variant="outline" disabled={mfaBusy}>
						{t.settings.mfaDisable}
					</Button>
				</Field.Field>
			</Field.FieldGroup>
		</form>
	{:else}
		<p class="text-sm text-muted-foreground">{t.settings.mfaNotEnabled}</p>
		{#if !mfaSetupSecret}
			<div>
				<Button variant="outline" size="sm" disabled={mfaBusy} onclick={() => void startMfaSetup()}>
					{t.settings.mfaEnable}
				</Button>
			</div>
		{:else}
			<div class="flex max-w-md flex-col gap-2 rounded-md border border-border p-3">
				<span class="text-xs text-muted-foreground">{t.settings.mfaScanHint}</span>
				<span class="text-xs font-medium">{t.settings.mfaSecret}</span>
				<code class="break-all font-mono text-sm">{mfaSetupSecret}</code>
				<form onsubmit={enableMfa}>
					<Field.FieldGroup>
						<Field.Field orientation="responsive" class="gap-2">
							<Field.FieldLabel for="mfa-code" class="sr-only">
								{t.settings.mfaCode}
							</Field.FieldLabel>
							<Input
								id="mfa-code"
								inputmode="numeric"
								autocomplete="one-time-code"
								placeholder={t.settings.mfaCode}
								bind:value={mfaCodeInput}
								required
							/>
							<Button type="submit" disabled={mfaBusy}>{t.settings.mfaEnable}</Button>
						</Field.Field>
					</Field.FieldGroup>
				</form>
			</div>
		{/if}
	{/if}
	{#if mfaRecoveryCodes}
		<div class="flex max-w-md flex-col gap-1 rounded-md bg-muted/60 p-3">
			<span class="text-xs font-medium">{t.settings.mfaRecoveryCodes}</span>
			<code class="grid grid-cols-2 gap-1 font-mono text-xs">
				{#each mfaRecoveryCodes as code (code)}
					<span>{code}</span>
				{/each}
			</code>
		</div>
	{/if}
	{#if mfaError}
		<Alert.Root variant="destructive">
			<Alert.Description>{mfaError}</Alert.Description>
		</Alert.Root>
	{/if}
</div>

<SettingsConfirmDialog
	open={confirmDisableOpen}
	title={t.settings.mfaDisable}
	confirmLabel={t.settings.mfaDisable}
	loading={mfaBusy}
	onConfirm={confirmDisableMfa}
	onCancel={() => (confirmDisableOpen = false)}
/>
