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
	import { createPasskeyCredential, isPasskeySupported } from '$lib/webauthn';
	import LogOutIcon from '@lucide/svelte/icons/log-out';
	import KeyRoundIcon from '@lucide/svelte/icons/key-round';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';

	interface PasskeyItem {
		id: number;
		name: string;
		credential_id: string;
		sign_count: number;
		last_used_at: number | null;
		created_at: number;
	}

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
	let passkeySupported = $state(false);
	let passkeys = $state<PasskeyItem[]>([]);
	let passkeyName = $state('');
	let passkeyBusy = $state(false);
	let passkeyError = $state<string | null>(null);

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

	async function loadPasskeys() {
		if (!authStore.token) return;
		try {
			passkeys = await apiRequest<PasskeyItem[]>('/api/v1/auth/passkeys');
		} catch {
			// ignore transient errors
		}
	}

	async function registerPasskey(event: SubmitEvent) {
		event.preventDefault();
		passkeyBusy = true;
		passkeyError = null;
		try {
			const start = await apiRequest<{
				challenge_token: string;
				public_key: Record<string, unknown>;
			}>('/api/v1/auth/passkeys/register/start', {
				method: 'POST',
				body: JSON.stringify({ rp_id: window.location.hostname })
			});
			const credential = await createPasskeyCredential(start.public_key);
			await apiRequest('/api/v1/auth/passkeys/register/finish', {
				method: 'POST',
				body: JSON.stringify({
					challenge_token: start.challenge_token,
					name: passkeyName.trim() || undefined,
					...credential
				})
			});
			passkeyName = '';
			toast('Passkey registered');
			await loadPasskeys();
		} catch (err) {
			if (err instanceof ApiClientError) {
				passkeyError = translateError(err.code);
			} else if (err instanceof Error && err.message) {
				passkeyError = err.message;
			} else {
				passkeyError = t.errors.NETWORK_ERROR;
			}
		} finally {
			passkeyBusy = false;
		}
	}

	async function deletePasskey(id: number) {
		passkeyBusy = true;
		passkeyError = null;
		try {
			await apiRequest(`/api/v1/auth/passkeys/${id}`, { method: 'DELETE' });
			await loadPasskeys();
		} catch (err) {
			passkeyError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			passkeyBusy = false;
		}
	}

	onMount(() => {
		passkeySupported = isPasskeySupported();
		void loadMfa();
		void loadPasskeys();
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

	<div class="flex flex-col gap-3 px-4 py-4">
		<div class="flex flex-col gap-0.5">
			<span class="flex items-center gap-1.5 text-sm font-medium">
				<KeyRoundIcon class="size-3.5" />
				Passkeys (WebAuthn)
			</span>
			<span class="text-xs text-muted-foreground">
				Sign in without a password using a hardware key or platform authenticator.
			</span>
		</div>
		{#if passkeySupported}
			<form class="flex max-w-md flex-col gap-2 sm:flex-row" onsubmit={registerPasskey}>
				<Input bind:value={passkeyName} placeholder="Device name (e.g. MacBook)" />
				<Button type="submit" variant="outline" disabled={passkeyBusy}>Register Passkey</Button>
			</form>
		{:else}
			<p class="text-xs text-muted-foreground">
				Passkeys require HTTPS or localhost in a WebAuthn-capable browser.
			</p>
		{/if}
		{#if passkeys.length > 0}
			<ul class="flex max-w-xl flex-col divide-y divide-border rounded-md border border-border">
				{#each passkeys as item (item.id)}
					<li class="flex items-center justify-between gap-3 px-3 py-2 text-sm">
						<div class="min-w-0">
							<p class="truncate font-medium">{item.name}</p>
							<p class="truncate font-mono text-[11px] text-muted-foreground">
								ID: {item.credential_id.slice(0, 18)}… · count {item.sign_count}
							</p>
						</div>
						<Button
							size="icon"
							variant="ghost"
							disabled={passkeyBusy}
							aria-label="Delete passkey"
							onclick={() => void deletePasskey(item.id)}
						>
							<Trash2Icon class="size-4" />
						</Button>
					</li>
				{/each}
			</ul>
		{/if}
		{#if passkeyError}
			<p class="text-sm text-destructive">{passkeyError}</p>
		{/if}
	</div>
</section>
