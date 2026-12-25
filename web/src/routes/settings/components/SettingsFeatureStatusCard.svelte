<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Badge } from '$lib/components/ui/badge';
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import { apiRequest, ApiClientError } from '$lib/api/client.svelte';
	import { messages, translateError } from '$lib/i18n/index.svelte';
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
			toast(`${item.label}: OK`);
			await load();
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			testingKey = null;
		}
	}

	function badgeVariant(status: 'on' | 'off' | 'error' | 'ok' | 'degraded'): 'default' | 'secondary' | 'destructive' {
		if (status === 'on' || status === 'ok') return 'default';
		if (status === 'error' || status === 'degraded') return 'destructive';
		return 'secondary';
	}

	onMount(() => {
		void load();
	});
</script>

<Card.Root>
	<Card.Header>
		<div class="flex items-center gap-2">
			<Card.Title class="text-sm font-medium">Feature Status</Card.Title>
			{#if data}
				<Badge variant={badgeVariant(data.status)} class="uppercase">
					{data.status}
				</Badge>
			{/if}
		</div>
		<Card.Description class="text-xs">
			Prometheus metrics: <code class="font-mono">/metrics</code>
		</Card.Description>
		<Card.Action>
			<Button size="sm" variant="outline" disabled={loading} onclick={() => void load()}>
				<RefreshCwIcon data-icon="inline-start" class={loading ? 'animate-spin' : ''} />
				{t.common.refresh ?? 'Refresh'}
			</Button>
		</Card.Action>
	</Card.Header>
	<Card.Content class="flex flex-col gap-3">
		{#if !data}
			<p class="text-xs text-muted-foreground">{loading ? 'Loading...' : 'Unavailable'}</p>
		{:else}
			<div class="flex flex-wrap gap-2">
				{#each data.sources as src (src.source)}
					<div class="flex items-center gap-2 rounded-md border border-border px-2.5 py-1 text-xs">
						<span class="font-medium uppercase">{src.source}</span>
						<span class="text-muted-foreground">{src.total} total / {src.failing} failing</span>
						<Badge variant={badgeVariant(src.status)} class="text-[10px] uppercase">{src.status}</Badge>
					</div>
				{/each}
			</div>
			<div class="divide-y divide-border rounded-md border border-border">
				{#each data.features as item (item.key)}
					<div class="flex flex-col gap-2 px-3 py-2 sm:flex-row sm:items-center sm:justify-between">
						<div class="min-w-0 flex-1">
							<div class="flex flex-wrap items-center gap-2">
								<span class="text-sm font-medium">{item.label}</span>
								<Badge variant={badgeVariant(item.status)} class="text-[10px] uppercase">
									{item.status}
								</Badge>
							</div>
							<p class="truncate text-xs text-muted-foreground">
								{item.detail}
								{#if item.dependencies.length > 0}
									· {item.dependencies.join(', ')}
								{/if}
							</p>
						</div>
						{#if item.test_endpoint}
							<Button
								size="sm"
								variant="outline"
								class="shrink-0"
								disabled={testingKey === item.key}
								onclick={() => void runTest(item)}
							>
								Test
							</Button>
						{/if}
					</div>
				{/each}
			</div>
		{/if}
	</Card.Content>
</Card.Root>
