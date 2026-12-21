<script lang="ts">
	import { onMount } from 'svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { i18n, LOCALES, messages, setLocale } from '$lib/i18n/index.svelte';
	import { applyTheme, themeState, type ThemeMode } from '$lib/theme.svelte';
	import { player, setSpeed } from '$lib/stores/player.svelte';
	import {
		apiRequest,
		authStore,
		setAuthToken,
		type ApiKeyInfo,
		type StorageUsage
	} from '$lib/api/client.svelte';
	import { formatBytes } from '$lib/utils/format';

	const t = $derived(messages());
	const themes: { mode: ThemeMode; label: string }[] = $derived([
		{ mode: 'light', label: t.settings.themeLight },
		{ mode: 'dark', label: t.settings.themeDark },
		{ mode: 'system', label: t.settings.themeSystem }
	]);
	const speeds = [1, 1.25, 1.5, 1.75, 2];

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

<div class="flex max-w-4xl flex-col gap-10">
	<div class="flex flex-col gap-1 border-b border-border pb-4">
		<h1 class="text-2xl font-semibold tracking-tight">{t.settings.title}</h1>
		<p class="text-sm text-muted-foreground">{t.settings.subtitle}</p>
	</div>

	<section class="flex flex-col gap-1">
		<h2 class="mb-2 text-xs font-medium tracking-wide text-muted-foreground">
			{t.settings.sectionGeneral}
		</h2>
		<div class="divide-y divide-border border-y border-border">
			<div class="flex flex-col justify-between gap-3 py-4 sm:flex-row sm:items-center">
				<span class="text-sm font-medium">{t.settings.appearance}</span>
				<div class="flex flex-wrap gap-2">
					{#each themes as item (item.mode)}
						<Button
							size="sm"
							variant={themeState.mode === item.mode ? 'default' : 'outline'}
							onclick={() => applyTheme(item.mode)}
						>
							{item.label}
						</Button>
					{/each}
				</div>
			</div>

			<div class="flex flex-col justify-between gap-3 py-4 sm:flex-row sm:items-center">
				<span class="text-sm font-medium">{t.settings.language}</span>
				<div class="flex flex-wrap gap-2">
					{#each LOCALES as locale (locale.code)}
						<Button
							size="sm"
							variant={i18n.locale === locale.code ? 'default' : 'outline'}
							onclick={() => setLocale(locale.code)}
						>
							{locale.label}
						</Button>
					{/each}
				</div>
			</div>
		</div>
	</section>

	<section class="flex flex-col gap-1">
		<h2 class="mb-2 text-xs font-medium tracking-wide text-muted-foreground">
			{t.settings.sectionPlayback}
		</h2>
		<div class="divide-y divide-border border-y border-border">
			<div class="flex flex-col justify-between gap-3 py-4 sm:flex-row sm:items-center">
				<span class="text-sm font-medium">{t.settings.playbackSpeed}</span>
				<div class="flex flex-wrap gap-2">
					{#each speeds as rate (rate)}
						<Button
							size="sm"
							variant={player.speed === rate ? 'default' : 'outline'}
							class="font-mono tabular-nums"
							onclick={() => setSpeed(rate)}
						>
							{rate}x
						</Button>
					{/each}
				</div>
			</div>

			<div class="flex items-center justify-between gap-4 py-4">
				<span class="text-sm font-medium">{t.settings.autoPlayNext}</span>
				<Button
					size="sm"
					variant={player.autoPlay ? 'default' : 'outline'}
					onclick={() => (player.autoPlay = !player.autoPlay)}
				>
					{player.autoPlay ? 'ON' : 'OFF'}
				</Button>
			</div>
		</div>
	</section>

	{#if authStore.token}
		<section class="flex flex-col gap-3">
			<div class="flex flex-col gap-0.5">
				<h2 class="text-xs font-medium tracking-wide text-muted-foreground">
					{t.settings.sectionAccount}
				</h2>
				<p class="text-xs text-muted-foreground">{t.settings.apiKeysDescription}</p>
			</div>

			<div class="divide-y divide-border border-y border-border">
				<div class="py-4">
					<form class="flex max-w-md items-center gap-2" onsubmit={createKey}>
						<Input bind:value={keyName} placeholder={t.settings.keyNamePlaceholder} required />
						<Button type="submit">{t.settings.createKey}</Button>
					</form>

					{#if newPlaintextKey}
						<div class="mt-3 border-l-2 border-primary bg-muted/50 px-3 py-2">
							<p class="mb-1 text-xs text-muted-foreground">{t.settings.copyOnceNotice}</p>
							<code class="break-all font-mono text-xs">{newPlaintextKey}</code>
						</div>
					{/if}
				</div>

				{#if apiKeys.length === 0}
					<p class="py-4 text-sm text-muted-foreground">{t.settings.noKeys}</p>
				{:else}
					{#each apiKeys as key (key.id)}
						<div class="flex items-center justify-between gap-4 py-3">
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
				{/if}

				<div class="flex items-center justify-between py-4">
					<span class="text-sm text-muted-foreground">
						{authStore.user?.email ?? t.auth.signedInAs}
					</span>
					<Button variant="outline" size="sm" onclick={signOut}>{t.auth.signOut}</Button>
				</div>
			</div>
		</section>

		{#if storage}
			<section class="flex flex-col gap-3">
				<div class="flex items-baseline justify-between">
					<h2 class="text-xs font-medium tracking-wide text-muted-foreground">
						{t.settings.sectionStorage}
					</h2>
					<span class="font-mono text-xs text-muted-foreground tabular-nums">
						{t.settings.totalUsed}: {formatBytes(storage.total_bytes)}
					</span>
				</div>
				<div class="divide-y divide-border border-y border-border">
					{#each storage.podcasts as item (item.podcast_id)}
						<div class="flex items-center justify-between py-3 text-sm">
							<span class="truncate">{item.title}</span>
							<span class="font-mono text-xs text-muted-foreground tabular-nums">
								{formatBytes(item.bytes)}
							</span>
						</div>
					{:else}
						<p class="py-4 text-sm text-muted-foreground">0 B</p>
					{/each}
				</div>
			</section>
		{/if}
	{/if}
</div>
