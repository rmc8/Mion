<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n } from '$lib/i18n/index.svelte';
	import { apiRequest } from '$lib/api/client.svelte';

	interface SummaryData {
		episode_id: number;
		summary: string;
		method: string;
		model: string | null;
		updated_at?: string;
	}

	interface SummaryResponse {
		episode_id: number;
		summary: SummaryData | null;
	}

	let { episodeId }: { episodeId: number } = $props();

	const labels = $derived(
		i18n.locale === 'ja'
			? {
					title: 'エピソード要約',
					generate: '要約を生成',
					generating: '生成中…',
					empty: '要約はまだありません。トランスクリプトから生成できます。',
					failed: '要約を生成できませんでした'
				}
			: {
					title: 'Episode summary',
					generate: 'Generate summary',
					generating: 'Generating…',
					empty: 'No summary yet. Generate one from the episode transcript.',
					failed: 'Could not generate the summary'
				}
	);

	let summary = $state<SummaryData | null>(null);
	let loading = $state(false);
	let generating = $state(false);

	async function load(id: number) {
		loading = true;
		try {
			const res = await apiRequest<SummaryResponse>(`/api/v1/episodes/${id}/summary`);
			if (episodeId === id) summary = res.summary;
		} catch {
			if (episodeId === id) summary = null;
		} finally {
			loading = false;
		}
	}

	async function generate() {
		const currentId = episodeId;
		generating = true;
		try {
			const res = await apiRequest<SummaryResponse>(`/api/v1/episodes/${currentId}/summary`, {
				method: 'POST',
				body: JSON.stringify({ method: 'auto' })
			});
			if (episodeId === currentId) summary = res.summary;
		} catch {
			toast.error(labels.failed);
		} finally {
			generating = false;
		}
	}

	$effect(() => {
		summary = null;
		void load(episodeId);
	});
</script>

<section class="flex max-w-3xl flex-col gap-3">
	<div class="flex flex-wrap items-center justify-between gap-2">
		<h2 class="text-sm font-medium text-muted-foreground">{labels.title}</h2>
		<Button size="sm" variant="outline" disabled={generating} onclick={() => void generate()}>
			{generating ? labels.generating : labels.generate}
		</Button>
	</div>
	{#if loading}
		<div class="flex flex-col gap-2">
			<Skeleton class="h-4 w-full" />
			<Skeleton class="h-4 w-4/5" />
		</div>
	{:else if summary}
		<p class="whitespace-pre-wrap text-sm leading-relaxed text-foreground/90">{summary.summary}</p>
		<span class="font-mono text-xs text-muted-foreground">
			{summary.method}{summary.model ? ` · ${summary.model}` : ''}
		</span>
	{:else}
		<p class="text-sm text-muted-foreground">{labels.empty}</p>
	{/if}
</section>
