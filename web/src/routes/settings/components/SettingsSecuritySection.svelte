<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		SESSION_TOKEN,
		setAuthToken
	} from '$lib/api/client.svelte';
	import LogOutIcon from '@lucide/svelte/icons/log-out';

	let { onSignOut }: { onSignOut: () => Promise<void> } = $props();

	const t = $derived(messages());
	let mfaEnabled = $state(false);
	let mfaSetupSecret = $state<string | null>(null);
	let mfaCodeInput = $state('');
	let mfaRecoveryCodes = $state<string[] | null>(null);
	let mfaDisablePassword = $state('');
	let mfaBusy = $state(false);
	let mfaError = $state<string | null>(null);
	let currentPassword = $state('');
	let newPassword = $state('');
	let passwordBusy = $state(false);

	async function loadMfa() {
		if (!authStore.token) return;
		try {
			const res = await apiRequest<{ enabled: boolean }>('/api/v1/auth/mfa');
			mfaEnabled = res.enabled;
		} catch {
			// ignore transient errors
		}
	}

	async function changePassword(event: SubmitEvent) {
		event.preventDefault();
		passwordBusy = true;
		try {
			await apiRequest('/api/v1/auth/password', {
				method: 'PATCH',
				body: JSON.stringify({
					current_password: currentPassword,
					new_password: newPassword
				})
			});
			setAuthToken(SESSION_TOKEN, authStore.user);
			currentPassword = '';
			newPassword = '';
			toast(t.settings.passwordUpdated);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			passwordBusy = false;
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

	async function disableMfa(event: SubmitEvent) {
		event.preventDefault();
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
		}
	}

	onMount(() => {
		void loadMfa();
	});
</script>

<section class="divide-y divide-border rounded-xl border border-border bg-card">
	<div class="flex flex-col gap-3 px-4 py-4">
		<span class="text-sm font-medium">{t.settings.changePassword}</span>
		<form class="grid max-w-xl gap-2 sm:grid-cols-[1fr_1fr_auto]" onsubmit={changePassword}>
			<Input
				type="password"
				autocomplete="current-password"
				bind:value={currentPassword}
				placeholder={t.settings.currentPassword}
				required
			/>
			<Input
				type="password"
				autocomplete="new-password"
				bind:value={newPassword}
				placeholder={t.settings.newPassword}
				required
			/>
			<Button type="submit" variant="outline" disabled={passwordBusy}>
				{t.common.save}
			</Button>
		</form>
	</div>

	<div class="flex items-center justify-between gap-4 px-4 py-3">
		<span class="truncate text-sm text-muted-foreground">
			{authStore.user?.email ?? t.auth.signedInAs}
		</span>
		<Button variant="outline" size="sm" onclick={onSignOut}>
			<LogOutIcon class="size-3.5" />
			{t.auth.signOut}
		</Button>
	</div>

	<div class="flex flex-col gap-3 px-4 py-4">
		<div class="flex flex-col gap-0.5">
			<span class="text-sm font-medium">{t.settings.mfa}</span>
			<span class="text-xs text-muted-foreground">{t.settings.mfaDescription}</span>
		</div>
		{#if mfaEnabled}
			<p class="text-sm">{t.settings.mfaEnabled}</p>
			<form class="flex max-w-md flex-col gap-2 sm:flex-row" onsubmit={disableMfa}>
				<Input
					type="password"
					autocomplete="current-password"
					bind:value={mfaDisablePassword}
					placeholder={t.settings.mfaDisablePassword}
					required
				/>
				<Button type="submit" variant="outline" disabled={mfaBusy}>
					{t.settings.mfaDisable}
				</Button>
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
					<form class="flex flex-col gap-2 sm:flex-row" onsubmit={enableMfa}>
						<Input
							inputmode="numeric"
							autocomplete="one-time-code"
							placeholder={t.settings.mfaCode}
							bind:value={mfaCodeInput}
							required
						/>
						<Button type="submit" disabled={mfaBusy}>{t.settings.mfaEnable}</Button>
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
			<p class="text-sm text-destructive">{mfaError}</p>
		{/if}
	</div>
</section>
