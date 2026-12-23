<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import * as Select from '$lib/components/ui/select';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		SESSION_TOKEN,
		setAuthToken,
		usesApiKeyHeader,
		type ApiKeyInfo,
		type User
	} from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import { resizeAvatar } from '$lib/utils/avatar';
	import LogOutIcon from '@lucide/svelte/icons/log-out';
	import ExternalLinkIcon from '@lucide/svelte/icons/external-link';

	interface ManagedUser {
		id: number;
		name: string;
		email: string;
		role: string;
		disabled: boolean;
	}

	let { onSignOut }: { onSignOut: () => Promise<void> } = $props();

	const t = $derived(messages());
	const isAdmin = $derived(authStore.user?.role === 'admin');

	let apiKeys = $state<ApiKeyInfo[]>([]);
	let keyName = $state('');
	let newPlaintextKey = $state<string | null>(null);
	let keyError = $state<string | null>(null);
	let mfaEnabled = $state(false);
	let mfaSetupSecret = $state<string | null>(null);
	let mfaCodeInput = $state('');
	let mfaRecoveryCodes = $state<string[] | null>(null);
	let mfaDisablePassword = $state('');
	let mfaBusy = $state(false);
	let mfaError = $state<string | null>(null);
	let avatarBusy = $state(false);
	let avatarInputEl = $state<HTMLInputElement | null>(null);

	// Account: password change, invites, users
	let currentPassword = $state('');
	let newPassword = $state('');
	let passwordBusy = $state(false);
	let inviteRole = $state('user');
	const roleOptions = ['admin', 'manager', 'user', 'guest'];
	let inviteCode = $state<string | null>(null);
	let inviteBusy = $state(false);
	let managedUsers = $state<ManagedUser[]>([]);

	function avatarSrc(value?: string | null): string | null {
		return value ? (value.startsWith('/') ? withBase(value) : value) : null;
	}

	function isCurrentKey(key: ApiKeyInfo): boolean {
		return Boolean(
			authStore.token &&
				!key.revoked_at &&
				usesApiKeyHeader(authStore.token) &&
				authStore.token.startsWith(key.key_prefix)
		);
	}

	async function loadAccountData() {
		if (!authStore.token) return;
		try {
			const [keysRes, mfaRes] = await Promise.all([
				apiRequest<ApiKeyInfo[]>('/api/v1/api-keys'),
				apiRequest<{ enabled: boolean }>('/api/v1/auth/mfa')
			]);
			apiKeys = keysRes;
			mfaEnabled = mfaRes.enabled;
		} catch {
			// ignore transient errors
		}
		if (authStore.user?.role === 'admin') {
			try {
				managedUsers = await apiRequest<ManagedUser[]>('/api/v1/users');
			} catch {
				// ignore when not authorized or offline
			}
		}
	}

	async function createKey(event: SubmitEvent) {
		event.preventDefault();
		keyError = null;
		newPlaintextKey = null;
		try {
			const res = await apiRequest<{ api_key: ApiKeyInfo; plaintext_key: string }>(
				'/api/v1/api-keys',
				{
					method: 'POST',
					body: JSON.stringify({ name: keyName })
				}
			);
			newPlaintextKey = res.plaintext_key;
			keyName = '';
			await loadAccountData();
		} catch (err) {
			keyError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function revokeKey(id: number) {
		keyError = null;
		try {
			await apiRequest(`/api/v1/api-keys/${id}`, { method: 'DELETE' });
			await loadAccountData();
		} catch (err) {
			keyError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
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
			await loadAccountData();
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			passwordBusy = false;
		}
	}

	async function createInvite() {
		inviteBusy = true;
		inviteCode = null;
		try {
			const res = await apiRequest<{ code: string }>('/api/v1/invites', {
				method: 'POST',
				body: JSON.stringify({ role: inviteRole, expires_in_hours: 72 })
			});
			inviteCode = res.code;
			toast(t.settings.inviteCreated);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			inviteBusy = false;
		}
	}

	async function toggleUserDisabled(target: ManagedUser) {
		try {
			const updated = await apiRequest<ManagedUser>(`/api/v1/users/${target.id}`, {
				method: 'PATCH',
				body: JSON.stringify({ disabled: !target.disabled })
			});
			managedUsers = managedUsers.map((u) => (u.id === updated.id ? updated : u));
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	async function updateUserRole(target: ManagedUser, role: string) {
		try {
			const updated = await apiRequest<ManagedUser>(`/api/v1/users/${target.id}`, {
				method: 'PATCH',
				body: JSON.stringify({ role })
			});
			managedUsers = managedUsers.map((u) => (u.id === updated.id ? updated : u));
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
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

	async function saveAvatar(avatar: string) {
		avatarBusy = true;
		try {
			const updated = await apiRequest<User>('/api/v1/auth/profile', {
				method: 'PATCH',
				body: JSON.stringify({ avatar })
			});
			authStore.user = updated;
			toast(t.settings.profileUpdated);
		} catch (err) {
			toast.error(
				err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR
			);
		} finally {
			avatarBusy = false;
		}
	}

	async function onAvatarSelected(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file) return;
		try {
			await saveAvatar(await resizeAvatar(file));
		} catch {
			toast.error(t.settings.profileIconInvalid);
		} finally {
			input.value = '';
		}
	}

	onMount(() => {
		void loadAccountData();
	});
</script>

<div class="flex flex-col gap-4">
	<h2 class="text-base font-medium">{t.settings.sectionAccount}</h2>

	<div class="flex flex-col gap-4 rounded-xl border border-border bg-card px-4 py-4 sm:flex-row sm:items-center sm:justify-between">
		<div class="flex items-center gap-4">
			<div
				class="flex size-16 shrink-0 items-center justify-center overflow-hidden rounded-full border border-border bg-secondary text-lg font-medium text-secondary-foreground"
			>
				{#if authStore.user?.avatar}
					<img src={avatarSrc(authStore.user.avatar)} alt="" class="size-full object-cover" />
				{:else}
					{(authStore.user?.name || authStore.user?.email || '?')
						.slice(0, 1)
						.toUpperCase()}
				{/if}
			</div>
			<div class="flex min-w-0 flex-col gap-0.5">
				<span class="text-sm font-medium">{t.settings.profileIcon}</span>
				<span class="text-xs text-muted-foreground">{t.settings.profileIconHint}</span>
			</div>
		</div>
		<div class="flex flex-wrap items-center gap-2">
			<input
				bind:this={avatarInputEl}
				type="file"
				accept="image/png,image/jpeg,image/webp,image/gif"
				class="hidden"
				onchange={onAvatarSelected}
			/>
			<Button
				type="button"
				variant="outline"
				size="sm"
				disabled={avatarBusy}
				onclick={() => avatarInputEl?.click()}
			>
				{t.settings.uploadIcon}
			</Button>
			{#if authStore.user?.avatar}
				<Button
					type="button"
					variant="ghost"
					size="sm"
					disabled={avatarBusy}
					onclick={() => void saveAvatar('')}
				>
					{t.settings.removeIcon}
				</Button>
			{/if}
		</div>
	</div>

	<section class="rounded-xl border border-border bg-card">
		<div class="border-b border-border px-4 py-3">
			<h3 class="text-sm font-medium">{t.settings.apiKeys}</h3>
			<p class="text-xs text-muted-foreground">{t.settings.apiKeysDescription}</p>
		</div>
		<div class="flex flex-col gap-3 p-4">
			<form class="flex max-w-md items-center gap-2" onsubmit={createKey}>
				<Input bind:value={keyName} placeholder={t.settings.keyNamePlaceholder} required />
				<Button type="submit" variant="outline" class="shrink-0">{t.settings.createKey}</Button>
			</form>

			{#if newPlaintextKey}
				<div class="border-s-2 border-primary bg-muted/40 px-3 py-2">
					<p class="mb-1 text-xs text-muted-foreground">{t.settings.copyOnceNotice}</p>
					<code class="break-all font-mono text-xs">{newPlaintextKey}</code>
				</div>
			{/if}
			{#if keyError}
				<p class="text-sm text-destructive">{keyError}</p>
			{/if}
			{#if apiKeys.length === 0}
				<p class="text-xs text-muted-foreground">{t.settings.noKeys}</p>
			{:else}
				<ul class="divide-y divide-border rounded-md border border-border">
					{#each apiKeys as key (key.id)}
						<li class="flex items-center justify-between gap-4 px-3 py-2">
							<div class="flex min-w-0 flex-col">
								<span class="truncate text-sm font-medium">{key.name}</span>
								<span class="font-mono text-xs text-muted-foreground">{key.key_prefix}…</span>
							</div>
							{#if key.revoked_at}
								<Badge variant="secondary">{t.settings.revoked}</Badge>
							{:else if isCurrentKey(key)}
								<Badge variant="outline">{t.settings.currentKey}</Badge>
							{:else}
								<Button size="sm" variant="ghost" onclick={() => void revokeKey(key.id)}>
									{t.settings.revoke}
								</Button>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		</div>
	</section>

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

	<section class="rounded-xl border border-border bg-card">
		<div class="flex flex-wrap items-center justify-between gap-2 border-b border-border px-4 py-3">
			<h3 class="text-sm font-medium">{t.settings.apiMcp}</h3>
			<div class="flex flex-wrap items-center gap-3 font-mono text-xs text-muted-foreground">
				<a
					href={withBase('/api/v1/openapi.json')}
					target="_blank"
					rel="noreferrer"
					class="inline-flex items-center gap-1 hover:text-foreground"
				>
					/api/v1/openapi.json
					<ExternalLinkIcon class="size-3" />
				</a>
				<a
					href={withBase('/api/v1/mcp')}
					target="_blank"
					rel="noreferrer"
					class="inline-flex items-center gap-1 hover:text-foreground"
				>
					/api/v1/mcp
					<ExternalLinkIcon class="size-3" />
				</a>
			</div>
		</div>
		<div class="p-4">
			<pre class="overflow-x-auto rounded-md border border-border bg-muted/40 p-3 font-mono text-xs leading-relaxed text-foreground">{JSON.stringify({
				mcpServers: {
					mion: {
						url: typeof window !== 'undefined' ? `${window.location.origin}${withBase('/api/v1/mcp')}` : '/api/v1/mcp',
						headers: { 'X-API-Key': '<YOUR_API_KEY>' }
					}
				}
			}, null, 2)}</pre>
		</div>
	</section>

	{#if isAdmin}
		<section class="rounded-xl border border-border bg-card">
			<div class="border-b border-border px-4 py-3">
				<h3 class="text-sm font-medium">{t.settings.invitesUsers}</h3>
			</div>
			<div class="flex flex-col gap-3 p-4">
				<div class="flex flex-wrap items-center gap-2">
					<Select.Root
						type="single"
						value={inviteRole}
						onValueChange={(v) => (inviteRole = v)}
					>
						<Select.Trigger class="w-28">{inviteRole}</Select.Trigger>
						<Select.Content>
							<Select.Group>
								{#each roleOptions as role (role)}
									<Select.Item value={role} label={role} />
								{/each}
							</Select.Group>
						</Select.Content>
					</Select.Root>
					<Button variant="outline" disabled={inviteBusy} onclick={() => void createInvite()}>
						{t.settings.createInvite}
					</Button>
				</div>
				{#if inviteCode}
					<code class="break-all rounded-md border border-border bg-muted/40 px-3 py-2 font-mono text-xs">{inviteCode}</code>
				{/if}
				<ul class="divide-y divide-border rounded-md border border-border">
					{#each managedUsers as u (u.id)}
						<li class="flex flex-wrap items-center justify-between gap-3 px-3 py-2">
							<div class="flex min-w-0 flex-col">
								<span class="truncate text-sm font-medium">{u.name}</span>
								<span class="truncate text-xs text-muted-foreground">{u.email}</span>
							</div>
							<div class="flex items-center gap-2">
								{#if u.disabled}
									<Badge variant="secondary">{t.settings.disabled}</Badge>
								{/if}
								{#if u.id === authStore.user?.id}
									<span class="font-mono text-xs text-muted-foreground">{u.role}</span>
								{:else}
									<Select.Root
										type="single"
										value={u.role}
										onValueChange={(v) => void updateUserRole(u, v)}
									>
										<Select.Trigger class="w-28" aria-label={t.settings.role}>{u.role}</Select.Trigger>
										<Select.Content>
											<Select.Group>
												{#each roleOptions as role (role)}
													<Select.Item value={role} label={role} />
												{/each}
											</Select.Group>
										</Select.Content>
									</Select.Root>
									<Button
										size="sm"
										variant="ghost"
										onclick={() => void toggleUserDisabled(u)}
									>
										{u.disabled ? t.settings.enable : t.settings.disable}
									</Button>
								{/if}
							</div>
						</li>
					{/each}
				</ul>
			</div>
		</section>
	{/if}
</div>
