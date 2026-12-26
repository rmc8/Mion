<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Spinner } from '$lib/components/ui/spinner';
	import * as Card from '$lib/components/ui/card';
	import { apiRequest, ApiClientError } from '$lib/api/client.svelte';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { cn } from '$lib/utils';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';

	interface FeatureItem {
		key: string;
		label: string;
		status: 'on' | 'off' | 'error';
		dependencies: string[];
		detail: string;
		test_endpoint?: string;
	}

	interface SourceHealth {
		source: string;
		total: number;
		failing: number;
		status: 'on' | 'off' | 'error';
	}

	interface FeaturesResponse {
		status: 'ok' | 'degraded' | 'error';
		version: string;
		features: FeatureItem[];
		sources: SourceHealth[];
	}

	const t = $derived(messages());
	let data = $state<FeaturesResponse | null>(null);
	let loading = $state(false);
	let testingKey = $state<string | null>(null);

	async function load() {
		loading = true;
		try {
			data = await apiRequest<FeaturesResponse>('/api/v1/system/features');
		} catch {
			data = null;
		} finally {
			loading = false;
		}
	}

	async function runTest(item: FeatureItem) {
		if (!item.test_endpoint) return;
		testingKey = item.key;
		try {
			await apiRequest(item.test_endpoint, {
				method: 'POST',
				body: JSON.stringify({})
			});
			toast(`${featureLabel(item)}: ${t.settings.statusOk}`);
			await load();
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			testingKey = null;
		}
	}

	function statusLabel(status: 'on' | 'off' | 'error' | 'ok' | 'degraded'): string {
		if (status === 'ok') return t.settings.statusOk;
		if (status === 'degraded') return t.settings.statusDegraded;
		if (status === 'error') return t.settings.statusError;
		if (status === 'on') return t.settings.statusOn;
		return t.settings.statusOff;
	}

	function dotClass(status: 'on' | 'off' | 'error' | 'ok' | 'degraded'): string {
		if (status === 'error' || status === 'degraded') return 'bg-destructive';
		if (status === 'off') return 'bg-muted-foreground/25';
		return 'bg-muted-foreground/50';
	}

	function barClass(status: 'on' | 'off' | 'error' | 'ok' | 'degraded'): string {
		if (status === 'error' || status === 'degraded') return 'bg-destructive';
		if (status === 'off') return 'bg-muted-foreground/25';
		return 'bg-primary';
	}

	function sourceLabel(source: string): string {
		if (source === 'rss') return 'RSS';
		if (source === 'youtube') return 'YouTube';
		return source;
	}

	function featureLabel(item: FeatureItem): string {
		const labels: Record<string, string> = {
			database: t.settings.featureDatabase,
			app_key: t.settings.featureAppKey,
			rss_sync: t.settings.featureRssSync,
			transcription: t.settings.transcription,
			embeddings: t.settings.embeddingTitle,
			rag: t.settings.ragTitle,
			webhook: t.settings.featureWebhook,
			web_push: t.settings.featureWebPush,
			smtp: t.settings.featureSmtp,
			passkeys: t.settings.passkeysTitle
		};
		return labels[item.key] ?? item.label;
	}

	function featureDetail(item: FeatureItem): string {
		const detail = item.detail;
		const exact: Record<string, string> = {
			Connected: t.home.connected,
			'Health check failed': t.settings.featureHealthCheckFailed,
			Enabled: t.settings.statusOn,
			Disabled: t.settings.disabled,
			'Not configured': t.settings.featureNotConfigured,
			Configured: t.settings.featureConfigured,
			'APP_KEY not set; secrets cannot be encrypted': t.settings.featureAppKeyMissing,
			'Reuses embedding provider': t.settings.featureReusesEmbedding
		};
		const exactMatch = exact[detail];
		if (exactMatch !== undefined) return exactMatch;
		const feeds = /^(\d+) feeds \((\d+) failing\)$/.exec(detail);
		if (feeds) {
			return `${feeds[1]} ${t.settings.featureFeeds} (${feeds[2]} ${t.settings.featureFailing})`;
		}
		const events = /^(\d+) events$/.exec(detail);
		if (events) return `${events[1]} ${t.settings.featureEvents}`;
		const subscriptions = /^(\d+) active subscriptions$/.exec(detail);
		if (subscriptions) return `${subscriptions[1]} ${t.settings.featureActiveSubscriptions}`;
		const credentials = /^(\d+) registered credentials$/.exec(detail);
		if (credentials) return `${credentials[1]} ${t.settings.featureRegisteredCredentials}`;
		return detail;
	}

	onMount(() => {
		void load();
	});
</script>

<Card.Root>
	<Card.Header>
		<div class="flex items-center gap-2">
			<span class="flex h-3 w-3 shrink-0 items-end justify-center gap-[2px]" aria-hidden="true">
				{#each ['h-1.5', 'h-3', 'h-2'] as height (height)}
					<span
						class={cn('w-0.5 rounded-full', height, data ? barClass(data.status) : 'bg-muted-foreground/30')}
					></span>
				{/each}
			</span>
			<Card.Title>{t.settings.featureStatus}</Card.Title>
			{#if data}
				<span class="text-xs text-muted-foreground">{statusLabel(data.status)}</span>
			{/if}
		</div>
		<Card.Description class="text-xs">
			{t.settings.prometheusMetrics}: <code class="font-mono">/metrics</code>
		</Card.Description>
		<Card.Action>
			<Button size="sm" variant="outline" disabled={loading} onclick={() => void load()}>
				{#if loading}
					<Spinner data-icon="inline-start" />
				{:else}
					<RefreshCwIcon data-icon="inline-start" />
				{/if}
				{t.common.refresh}
			</Button>
		</Card.Action>
	</Card.Header>
	<Card.Content class="flex flex-col gap-4">
		{#if !data}
			<p class="text-xs text-muted-foreground">{loading ? t.common.loading : t.settings.featureUnavailable}</p>
		{:else}
			<div class="flex flex-wrap items-center gap-x-5 gap-y-2 text-xs">
				{#each data.sources as src (src.source)}
					<div class="inline-flex items-center gap-2">
						<span class={cn('size-1.5 rounded-full', dotClass(src.status))} aria-hidden="true"></span>
						<span class="font-medium text-foreground">{sourceLabel(src.source)}</span>
						<span class="font-mono tabular-nums text-muted-foreground">
							{src.total} {t.settings.featureTotal} / {src.failing} {t.settings.featureFailing}
						</span>
						<span class="text-muted-foreground">{statusLabel(src.status)}</span>
					</div>
				{/each}
			</div>
			<div class="divide-y divide-border rounded-sm border border-border">
				{#each data.features as item (item.key)}
					<div class="flex flex-col gap-2 px-4 py-3 sm:flex-row sm:items-center sm:justify-between">
						<div class="min-w-0 flex-1">
							<div class="flex flex-wrap items-center gap-2">
								<span class="text-sm font-medium">{featureLabel(item)}</span>
								<span class="inline-flex items-center gap-1.5 text-xs text-muted-foreground">
									<span class={cn('size-1.5 rounded-full', dotClass(item.status))} aria-hidden="true"></span>
									{statusLabel(item.status)}
								</span>
							</div>
							<p class="break-words text-xs text-muted-foreground">
								{featureDetail(item)}
								{#if item.dependencies.length > 0}
									<span class="font-mono"> · {item.dependencies.join(', ')}</span>
								{/if}
							</p>
						</div>
						{#if item.test_endpoint}
							<Button
								size="sm"
								variant="ghost"
								class="shrink-0"
								disabled={testingKey === item.key}
								aria-busy={testingKey === item.key}
								onclick={() => void runTest(item)}
							>
								{t.settings.featureTest}
							</Button>
						{/if}
					</div>
				{/each}
			</div>
		{/if}
	</Card.Content>
</Card.Root>
