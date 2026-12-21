<script lang="ts">
	import { onMount } from 'svelte';
	import * as Card from '$lib/components/ui/card';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { i18n, LOCALES, messages, setLocale } from '$lib/i18n/index.svelte';
	import { applyTheme, themeState, type ThemeMode } from '$lib/theme.svelte';
	import { apiRequest, authStore, setAuthToken, type ApiKeyInfo, type StorageUsage } from '$lib/api/client';
	import { formatBytes } from '$lib/utils/format';

	const t = $derived(messages());
	const themes: { mode: ThemeMode; label: string }[] = $derived([
		{ mode: 'light', label: t.settings.themeLight },
		{ mode: 'dark', label: t.settings.themeDark },
		{ mode: 'system', label: t.settings.themeSystem }
	]);

	let apiKeys = $state<ApiKeyInfo[]>([]);
	let storage = $state<StorageUsage | null>(null);
	let keyName = $state('');
	let newPlaintextKey = $state<string | null>(null);

	async function load() {
		if (!authStore.token) return;
		apiKeys = await apiRequest<ApiKeyInfo[]>('/api/v1/api-keys');
		storage = await apiRequest<StorageUsage>('/api/v1/storage/usage');
	}

	async function createKey(event: SubmitEvent) {
		event.preventDefault();
		if (!keyName.trim()) return;
		const res = await apiRequest<{ api_key: ApiKeyInfo; plaintext_key: string }>('/api/v1/api-keys', {
			method: 'POST',
			body: JSON.stringify({ name: keyName.trim() })
		});
		newPlaintextKey = res.plaintext_key;
		keyName = '';
		await load();
	}

	async function revokeKey(id: number) {
		await apiRequest(`/api/v1/api-keys/${id}`, { method: 'DELETE' });
		await load();
	}

	function signOut() {
		setAuthToken(null, null);
		apiKeys = [];
		storage = null;
	}

	onMount(load);
</script>

<div class="flex flex-col gap-6">
	<div class="flex flex-col gap-1">
		<h1 class="text-2xl font-semibold tracking-tight">{t.settings.title}</h1>
		<p class="text-sm text-muted-foreground">{t.settings.subtitle}</p>
	</div>

	<div class="grid grid-cols-1 gap-6 md:grid-cols-2">
		<Card.Root>
			<Card.Header>
				<Card.Title class="text-base">{t.settings.appearance}</Card.Title>
			</Card.Header>
			<Card.Content class="flex flex-wrap gap-2">
				{#each themes as item (item.mode)}
					<Button
						size="sm"
						variant={themeState.mode === item.mode ? 'default' : 'outline'}
						onclick={() => applyTheme(item.mode)}
					>
						{item.label}
					</Button>
				{/each}
			</Card.Content>
		</Card.Root>

		<Card.Root>
			<Card.Header>
				<Card.Title class="text-base">{t.settings.language}</Card.Title>
			</Card.Header>
			<Card.Content class="flex flex-wrap gap-2">
				{#each LOCALES as locale (locale.code)}
					<Button
						size="sm"
						variant={i18n.locale === locale.code ? 'default' : 'outline'}
						onclick={() => setLocale(locale.code)}
					>
						{locale.label}
					</Button>
				{/each}
			</Card.Content>
		</Card.Root>
	</div>

	{#if authStore.token}
		<Card.Root>
			<Card.Header>
				<Card.Title class="text-base">{t.settings.apiKeys}</Card.Title>
				<Card.Description>{t.settings.apiKeysDescription}</Card.Description>
			</Card.Header>
			<Card.Content class="flex flex-col gap-4">
				<form class="flex max-w-md items-center gap-2" onsubmit={createKey}>
					<Input bind:value={keyName} placeholder={t.settings.keyNamePlaceholder} required />
					<Button type="submit">{t.settings.createKey}</Button>
				</form>

				{#if newPlaintextKey}
					<div class="rounded-md border border-border bg-secondary p-3">
						<p class="mb-1 text-xs text-muted-foreground">{t.settings.copyOnceNotice}</p>
						<code class="break-all font-mono text-xs">{newPlaintextKey}</code>
					</div>
				{/if}

				{#if apiKeys.length === 0}
					<p class="text-sm text-muted-foreground">{t.settings.noKeys}</p>
				{:else}
					<div class="flex flex-col gap-2">
						{#each apiKeys as key (key.id)}
							<div class="flex items-center justify-between gap-4 border-b border-border py-2 last:border-b-0">
								<div class="flex min-w-0 flex-col">
									<span class="truncate text-sm font-medium">{key.name}</span>
									<span class="font-mono text-xs text-muted-foreground">{key.key_prefix}…</span>
								</div>
								{#if key.revoked_at}
									<Badge variant="secondary">{t.settings.revoked}</Badge>
								{:else}
									<Button size="sm" variant="ghost" onclick={() => void revokeKey(key.id)}>
										{t.settings.revoke}
									</Button>
								{/if}
							</div>
						{/each}
					</div>
				{/if}
			</Card.Content>
		</Card.Root>

		{#if storage}
			<Card.Root>
				<Card.Header>
					<Card.Title class="text-base">{t.settings.storage}</Card.Title>
					<Card.Description class="font-mono tabular-nums">
						{t.settings.totalUsed}: {formatBytes(storage.total_bytes)}
					</Card.Description>
				</Card.Header>
				{#if storage.podcasts.length > 0}
					<Card.Content class="flex flex-col gap-2">
						{#each storage.podcasts as item (item.podcast_id)}
							<div class="flex items-center justify-between text-sm">
								<span class="truncate">{item.title}</span>
								<span class="font-mono text-xs text-muted-foreground tabular-nums">
									{formatBytes(item.bytes)}
								</span>
							</div>
						{/each}
					</Card.Content>
				{/if}
			</Card.Root>
		{/if}

		<div>
			<Button variant="outline" onclick={signOut}>{t.auth.signOut}</Button>
		</div>
	{/if}
</div>
