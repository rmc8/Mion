<script lang="ts">
	import { onMount } from 'svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		usesApiKeyHeader,
		type ApiKeyInfo
	} from '$lib/api/client.svelte';
	import { withBase, BASE_PATH } from '$lib/api/base';
	import {
		buildMobilePairingUrl,
		createQrDataUrl,
		pairingServerUrl
	} from '$lib/mobile-pairing';
	import ExternalLinkIcon from '@lucide/svelte/icons/external-link';

	const t = $derived(messages());
	let apiKeys = $state<ApiKeyInfo[]>([]);
	let keyName = $state('');
	let newPlaintextKey = $state<string | null>(null);
	let newPairingCode = $state<string | null>(null);
	let keyError = $state<string | null>(null);

	const pairingPayload = $derived(
		newPlaintextKey
			? buildMobilePairingUrl(
					pairingServerUrl(window.location.origin, BASE_PATH),
					newPlaintextKey,
					newPairingCode ?? undefined
				)
			: null
	);
	const pairingQrDataUrl = $derived(pairingPayload ? createQrDataUrl(pairingPayload) : null);

	function isCurrentKey(key: ApiKeyInfo): boolean {
		return Boolean(
			authStore.token &&
				!key.revoked_at &&
				usesApiKeyHeader(authStore.token) &&
				authStore.token.startsWith(key.key_prefix)
		);
	}

	async function loadKeys() {
		if (!authStore.token) return;
		try {
			apiKeys = await apiRequest<ApiKeyInfo[]>('/api/v1/api-keys');
		} catch {
			// ignore transient errors
		}
	}

	async function createKey(event: SubmitEvent) {
		event.preventDefault();
		keyError = null;
		newPlaintextKey = null;
		newPairingCode = null;
		const name = keyName.trim();
		try {
			const res = await apiRequest<{ api_key: ApiKeyInfo; plaintext_key: string }>(
				'/api/v1/api-keys',
				{
					method: 'POST',
					body: JSON.stringify({ name })
				}
			);
			newPlaintextKey = res.plaintext_key;
			try {
				const pairing = await apiRequest<{ code: string }>('/api/v1/pairing/codes', {
					method: 'POST',
					body: JSON.stringify({ device_name: name || 'MionMobile' })
				});
				newPairingCode = pairing.code;
			} catch {
				// Older servers may not support pairing codes; keep the direct-key QR fallback.
			}
			keyName = '';
			await loadKeys();
		} catch (err) {
			keyError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function revokeKey(id: number) {
		keyError = null;
		try {
			await apiRequest(`/api/v1/api-keys/${id}`, { method: 'DELETE' });
			await loadKeys();
		} catch (err) {
			keyError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	onMount(() => {
		void loadKeys();
	});
</script>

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
			{#if pairingQrDataUrl}
				<div class="flex flex-col gap-4 rounded-lg border border-border p-3 sm:flex-row sm:items-center">
					<img
						src={pairingQrDataUrl}
						alt={t.settings.pairMobile}
						class="mx-auto size-44 shrink-0 rounded-md bg-white p-1 sm:mx-0"
					/>
					<div class="flex min-w-0 flex-col gap-1">
						<h4 class="text-sm font-medium">{t.settings.pairMobile}</h4>
						<p class="text-xs text-muted-foreground">{t.settings.pairMobileDescription}</p>
						<p class="mt-1 break-all font-mono text-[11px] text-muted-foreground">
							{pairingServerUrl(window.location.origin, BASE_PATH)}
						</p>
					</div>
				</div>
			{/if}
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
