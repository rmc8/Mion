<script lang="ts">
	import { onMount } from 'svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Label } from '$lib/components/ui/label';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		SESSION_TOKEN,
		setAuthToken,
		type User
	} from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import { getPasskeyAssertion, isPasskeySupported, PasskeyError } from '$lib/webauthn';

	let {
		needsSetup,
		onAuthenticated
	}: {
		needsSetup: boolean;
		onAuthenticated: () => Promise<void>;
	} = $props();

	const t = $derived(messages());
	let authError = $state<string | null>(null);
	let name = $state('');
	let email = $state('');
	let password = $state('');
	let totpCode = $state('');
	let mfaRequired = $state(false);
	let submitting = $state(false);
	let passkeySupported = $state(false);
	let passkeyBusy = $state(false);
	let oidcConfig = $state<{ enabled: boolean; provider_name: string; login_url: string | null }>({
		enabled: false,
		provider_name: 'SSO',
		login_url: null
	});

	async function handleSubmit(event: SubmitEvent) {
		event.preventDefault();
		authError = null;
		submitting = true;
		try {
			if (needsSetup) {
				const res = await apiRequest<{ user: User; plaintext_key: string }>('/api/v1/setup', {
					method: 'POST',
					body: JSON.stringify({ name, email, password })
				});
				setAuthToken(SESSION_TOKEN, res.user);
			} else {
				const res = await apiRequest<{ user: User; plaintext_key: string }>('/api/v1/auth/login', {
					method: 'POST',
					body: JSON.stringify({
						email,
						password,
						device_name: 'Web',
						totp_code: mfaRequired ? totpCode : undefined
					})
				});
				setAuthToken(SESSION_TOKEN, res.user);
			}
			password = '';
			totpCode = '';
			mfaRequired = false;
			authError = null;
			await onAuthenticated();
		} catch (err) {
			if (err instanceof ApiClientError && err.code === 'MFA_REQUIRED') {
				mfaRequired = true;
				authError = t.errors.MFA_REQUIRED;
			} else {
				authError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			}
		} finally {
			submitting = false;
		}
	}

	async function handlePasskeyLogin() {
		authError = null;
		passkeyBusy = true;
		try {
			const start = await apiRequest<{
				challenge_token: string;
				public_key: Record<string, unknown>;
			}>('/api/v1/auth/passkeys/login/start', {
				method: 'POST',
				body: JSON.stringify({
					email: email.trim() || undefined,
					rp_id: window.location.hostname
				})
			});
			const assertion = await getPasskeyAssertion(start.public_key);
			const res = await apiRequest<{ user: User; plaintext_key: string }>(
				'/api/v1/auth/passkeys/login/finish',
				{
					method: 'POST',
					body: JSON.stringify({
						challenge_token: start.challenge_token,
						...assertion,
						device_name: 'Passkey (Web)'
					})
				}
			);
			setAuthToken(SESSION_TOKEN, res.user);
			await onAuthenticated();
		} catch (err) {
			if (err instanceof ApiClientError) {
				authError = translateError(err.code);
			} else if (err instanceof PasskeyError) {
				authError = translateError(err.code);
			} else if (err instanceof Error && err.message) {
				authError = err.message;
			} else {
				authError = t.errors.NETWORK_ERROR;
			}
		} finally {
			passkeyBusy = false;
		}
	}

	onMount(() => {
		passkeySupported = isPasskeySupported();
		void (async () => {
			try {
				const res = await fetch(withBase('/api/v1/auth/oidc/config'));
				if (res.ok) {
					oidcConfig = await res.json();
				}
			} catch {
				// ignore when OIDC config is unavailable
			}
		})();
	});
</script>

<section class="max-w-sm">
	<div class="mb-4 flex flex-col gap-1">
		<h2 class="text-lg font-medium">{needsSetup ? t.auth.setupTitle : t.auth.loginTitle}</h2>
		<p class="text-sm text-muted-foreground">
			{needsSetup ? t.auth.setupDescription : t.auth.loginDescription}
		</p>
	</div>

	<form class="flex flex-col gap-4" onsubmit={handleSubmit}>
		{#if needsSetup}
			<div class="flex flex-col gap-1.5">
				<Label for="setup-name">{t.auth.name}</Label>
				<Input id="setup-name" bind:value={name} required />
			</div>
		{/if}
		<div class="flex flex-col gap-1.5">
			<Label for="auth-email">{t.auth.email}</Label>
			<Input id="auth-email" type="email" bind:value={email} required />
		</div>
		<div class="flex flex-col gap-1.5">
			<Label for="auth-password">{t.auth.password}</Label>
			<Input id="auth-password" type="password" autocomplete="current-password" bind:value={password} required />
		</div>
		{#if mfaRequired}
			<div class="flex flex-col gap-1.5">
				<Label for="auth-mfa">{t.auth.mfaCode}</Label>
				<Input
					id="auth-mfa"
					inputmode="numeric"
					autocomplete="one-time-code"
					bind:value={totpCode}
					required
				/>
			</div>
		{/if}
		{#if authError}
			<p class="text-sm text-destructive">{authError}</p>
		{/if}
		<Button type="submit" disabled={submitting || passkeyBusy}>
			{needsSetup ? t.auth.createAdmin : t.auth.signIn}
		</Button>
		{#if !needsSetup && passkeySupported}
			<Button
				type="button"
				variant="outline"
				disabled={submitting || passkeyBusy}
				onclick={() => void handlePasskeyLogin()}
			>
				{t.auth.passkeySignIn}
			</Button>
		{/if}
		{#if !needsSetup && oidcConfig.enabled && oidcConfig.login_url}
			<div class="relative py-1 text-center">
				<div class="absolute inset-0 flex items-center">
					<span class="w-full border-t border-border"></span>
				</div>
				<span class="relative bg-background px-2 text-xs text-muted-foreground">
					{oidcConfig.provider_name}
				</span>
			</div>
			<Button variant="outline" href={oidcConfig.login_url}>
				{t.auth.signIn} ({oidcConfig.provider_name})
			</Button>
		{/if}
	</form>
</section>
