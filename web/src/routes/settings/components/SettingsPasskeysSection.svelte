<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as Alert from '$lib/components/ui/alert';
	import * as Field from '$lib/components/ui/field';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, authStore } from '$lib/api/client.svelte';
	import { createPasskeyCredential, isPasskeySupported, PasskeyError } from '$lib/webauthn';
	import KeyRoundIcon from '@lucide/svelte/icons/key-round';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import SettingsConfirmDialog from './SettingsConfirmDialog.svelte';

	interface PasskeyItem {
		id: number;
		name: string;
		credential_id: string;
		sign_count: number;
		last_used_at: number | null;
		created_at: number;
	}

	const t = $derived(messages());
	let passkeySupported = $state(false);
	let passkeys = $state.raw<PasskeyItem[]>([]);
	let passkeyName = $state('');
	let passkeyBusy = $state(false);
	let passkeyError = $state<string | null>(null);
	let confirmDeleteId = $state<number | null>(null);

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
			toast(t.settings.passkeyRegistered);
			await loadPasskeys();
		} catch (err) {
			if (err instanceof ApiClientError) {
				passkeyError = translateError(err.code);
			} else if (err instanceof PasskeyError) {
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

	async function confirmDeletePasskey() {
		if (confirmDeleteId === null) return;
		passkeyBusy = true;
		passkeyError = null;
		try {
			await apiRequest(`/api/v1/auth/passkeys/${confirmDeleteId}`, { method: 'DELETE' });
			await loadPasskeys();
		} catch (err) {
			passkeyError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			passkeyBusy = false;
			confirmDeleteId = null;
		}
	}

	onMount(() => {
		passkeySupported = isPasskeySupported();
		void loadPasskeys();
	});
</script>

<div class="flex flex-col gap-3 px-4 py-4">
	<div class="flex flex-col gap-0.5">
		<span class="flex items-center gap-1.5 text-sm font-medium">
			<KeyRoundIcon class="size-3.5" />
			{t.settings.passkeysTitle}
		</span>
		<span class="text-xs text-muted-foreground">
			{t.settings.passkeysDescription}
		</span>
	</div>
	{#if passkeySupported}
		<form onsubmit={registerPasskey}>
			<Field.FieldGroup class="max-w-md">
				<Field.Field orientation="responsive" class="gap-2">
					<Field.FieldLabel for="passkey-name" class="sr-only">
						{t.settings.passkeyNamePlaceholder}
					</Field.FieldLabel>
					<Input
						id="passkey-name"
						bind:value={passkeyName}
						placeholder={t.settings.passkeyNamePlaceholder}
					/>
					<Button type="submit" variant="outline" disabled={passkeyBusy}>
						{t.settings.registerPasskey}
					</Button>
				</Field.Field>
			</Field.FieldGroup>
		</form>
	{:else}
		<p class="text-xs text-muted-foreground">
			{t.settings.passkeysUnsupported}
		</p>
	{/if}
	{#if passkeys.length > 0}
		<ul class="flex max-w-xl flex-col divide-y divide-border rounded-md border border-border">
			{#each passkeys as item (item.id)}
				<li class="flex items-center justify-between gap-3 px-3 py-2 text-sm">
					<div class="min-w-0">
						<p class="truncate font-medium">{item.name}</p>
						<p class="truncate font-mono text-[11px] text-muted-foreground">
							ID: {item.credential_id.slice(0, 18)}… · {item.sign_count} {t.settings.passkeyUsage}
						</p>
					</div>
					<Button
						size="icon"
						variant="ghost"
						disabled={passkeyBusy}
						aria-label={t.settings.deletePasskey}
						onclick={() => (confirmDeleteId = item.id)}
					>
						<Trash2Icon />
					</Button>
				</li>
			{/each}
		</ul>
	{/if}
	{#if passkeyError}
		<Alert.Root variant="destructive">
			<Alert.Description>{passkeyError}</Alert.Description>
		</Alert.Root>
	{/if}
</div>

<SettingsConfirmDialog
	open={confirmDeleteId !== null}
	title={t.common.delete}
	confirmLabel={t.common.delete}
	loading={passkeyBusy}
	onConfirm={confirmDeletePasskey}
	onCancel={() => (confirmDeleteId = null)}
/>
