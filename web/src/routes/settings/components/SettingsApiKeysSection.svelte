<script lang="ts">
	import { onMount } from 'svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import * as Alert from '$lib/components/ui/alert';
	import * as Card from '$lib/components/ui/card';
	import * as Field from '$lib/components/ui/field';
	import * as Select from '$lib/components/ui/select';
	import { Separator } from '$lib/components/ui/separator';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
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

	const REVOKED_VISIBLE_MS = 24 * 60 * 60 * 1000;
	const t = $derived(messages());
	let apiKeys = $state.raw<ApiKeyInfo[]>([]);
	let keyName = $state('');
	let expiresInDays = $state('0');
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
	const expiryOptions = $derived([
		{ value: '0', label: t.settings.keyExpiresNever },
		{ value: '30', label: t.settings.keyExpires30 },
		{ value: '90', label: t.settings.keyExpires90 },
		{ value: '180', label: t.settings.keyExpires180 },
		{ value: '365', label: t.settings.keyExpires365 }
	]);
	const expiryLabel = $derived(
		expiryOptions.find((option) => option.value === expiresInDays)?.label ?? t.settings.keyExpiresNever
	);
	const dateFormatter = $derived(
		new Intl.DateTimeFormat(i18n.locale === 'ja' ? 'ja-JP' : i18n.locale, { dateStyle: 'medium' })
	);

	function parseKeyDate(value: string): Date {
		const numeric = Number(value);
		if (Number.isFinite(numeric) && value.trim() !== '') {
			return new Date(numeric * 1000);
		}
		return new Date(value);
	}

	function formatKeyDate(value: string): string {
		const date = parseKeyDate(value);
		return Number.isNaN(date.getTime()) ? value : dateFormatter.format(date);
	}

	function isExpired(key: ApiKeyInfo): boolean {
		return Boolean(key.expires_at && parseKeyDate(key.expires_at).getTime() <= Date.now());
	}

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
			const keys = await apiRequest<ApiKeyInfo[]>('/api/v1/api-keys');
			const cutoff = Date.now() - REVOKED_VISIBLE_MS;
			apiKeys = keys.filter(
				(key) => !key.revoked_at || parseKeyDate(key.revoked_at).getTime() > cutoff
			);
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
					body: JSON.stringify({ name, expires_in_days: Number(expiresInDays) })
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
			expiresInDays = '0';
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

<Card.Root class="gap-0 py-0">
	<Card.Header class="gap-1 border-b px-4 py-3">
		<Card.Title class="text-sm">{t.settings.apiKeys}</Card.Title>
		<Card.Description class="text-xs">{t.settings.apiKeysDescription}</Card.Description>
	</Card.Header>
	<Card.Content class="flex flex-col gap-3 p-4">
		<form onsubmit={createKey}>
			<Field.FieldGroup>
				<Field.Field orientation="responsive" class="items-center gap-2">
					<Field.FieldLabel for="new-key-name" class="sr-only">
						{t.settings.keyNamePlaceholder}
					</Field.FieldLabel>
					<Input
						id="new-key-name"
						bind:value={keyName}
						placeholder={t.settings.keyNamePlaceholder}
						class="sm:flex-1"
						required
					/>
					<Select.Root
						type="single"
						value={expiresInDays}
						onValueChange={(value) => {
							if (value) expiresInDays = value;
						}}
					>
						<Select.Trigger class="w-full sm:w-40" aria-label={t.settings.keyExpires}>
							{expiryLabel}
						</Select.Trigger>
						<Select.Content>
							<Select.Group>
								{#each expiryOptions as option (option.value)}
									<Select.Item value={option.value} label={option.label} />
								{/each}
							</Select.Group>
						</Select.Content>
					</Select.Root>
					<Button type="submit" variant="outline" class="shrink-0">{t.settings.createKey}</Button>
				</Field.Field>
			</Field.FieldGroup>
		</form>

		{#if newPlaintextKey}
			<Alert.Root>
				<Alert.Title>{t.settings.copyOnceNotice}</Alert.Title>
				<Alert.Description>
					<code class="break-all font-mono text-xs">{newPlaintextKey}</code>
				</Alert.Description>
			</Alert.Root>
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
			<Alert.Root variant="destructive">
				<Alert.Description>{keyError}</Alert.Description>
			</Alert.Root>
		{/if}
		{#if apiKeys.length === 0}
			<p class="text-xs text-muted-foreground">{t.settings.noKeys}</p>
		{:else}
			<ul class="divide-y divide-border rounded-md border border-border">
				{#each apiKeys as key (key.id)}
					<li class="flex items-center justify-between gap-4 px-3 py-2">
						<div class="flex min-w-0 flex-col gap-0.5">
							<span class="truncate text-sm font-medium">{key.name}</span>
							<span class="font-mono text-xs text-muted-foreground">{key.key_prefix}…</span>
							<span class="text-xs text-muted-foreground">
								{t.settings.keyCreated}: {formatKeyDate(key.created_at)}
								· {t.settings.keyExpires}:
								{#if key.expires_at}
									{formatKeyDate(key.expires_at)}
								{:else}
									{t.settings.keyExpiresNever}
								{/if}
								{#if key.revoked_at}
									· {t.settings.keyRevokedAt}: {formatKeyDate(key.revoked_at)}
								{/if}
							</span>
						</div>
						<div class="flex shrink-0 items-center gap-2">
							{#if key.revoked_at}
								<Badge variant="secondary">{t.settings.revoked}</Badge>
							{:else}
								{#if isExpired(key)}
									<Badge variant="outline">{t.settings.keyExpired}</Badge>
								{:else if isCurrentKey(key)}
									<Badge variant="outline">{t.settings.currentKey}</Badge>
								{:else}
									<Badge variant="secondary">{t.settings.keyActive}</Badge>
								{/if}
								{#if !isCurrentKey(key)}
									<Button
										size="sm"
										variant="ghost"
										class="text-muted-foreground hover:text-destructive"
										onclick={() => void revokeKey(key.id)}
									>
										{t.settings.revoke}
									</Button>
								{/if}
							{/if}
						</div>
					</li>
				{/each}
			</ul>
		{/if}
	</Card.Content>
</Card.Root>

<Card.Root class="gap-0 py-0">
	<Card.Header class="flex-row flex-wrap items-center justify-between gap-2 border-b px-4 py-3">
		<Card.Title class="text-sm">{t.settings.apiMcp}</Card.Title>
		<Card.Action class="flex flex-wrap items-center gap-3 font-mono text-xs text-muted-foreground">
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
		</Card.Action>
	</Card.Header>
	<Separator />
	<Card.Content class="p-4">
		<pre class="overflow-x-auto rounded-md border border-border bg-muted/40 p-3 font-mono text-xs leading-relaxed text-foreground">{JSON.stringify({
			mcpServers: {
				mion: {
					url: typeof window !== 'undefined' ? `${window.location.origin}${withBase('/api/v1/mcp')}` : '/api/v1/mcp',
					headers: { 'X-API-Key': '<YOUR_API_KEY>' }
				}
			}
		}, null, 2)}</pre>
	</Card.Content>
</Card.Root>
