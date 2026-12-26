<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as Empty from '$lib/components/ui/empty';
	import { messages } from '$lib/i18n/index.svelte';
	import {
		apiRequest,
		type Episode,
		type SemanticSearchResponse,
		type TranscriptSearchResult
	} from '$lib/api/client.svelte';
	import { playEpisode, player, seekTo } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import PlusIcon from '@lucide/svelte/icons/plus';

	let { onQueued }: { onQueued: () => void } = $props();

	const t = $derived(messages());
	let searchQuery = $state('');
	let lastSearch = $state('');
	let searchResults = $state.raw<TranscriptSearchResult[]>([]);
	let searchLoading = $state(false);
	let searchGeneration = 0;
	let activeRequest: AbortController | null = null;

	const normalizedSearch = $derived(lastSearch.trim().toLowerCase());
	const matchingChapters = $derived.by(() => {
		if (!normalizedSearch) return [];
		return player.chapters.filter((chapter) => chapter.title.toLowerCase().includes(normalizedSearch));
	});

	$effect(() => {
		return () => {
			searchGeneration++;
			activeRequest?.abort();
		};
	});

	async function runPlayerSearch() {
		const term = searchQuery.trim();
		if (!term) {
			searchGeneration++;
			activeRequest?.abort();
			activeRequest = null;
			lastSearch = '';
			searchResults = [];
			searchLoading = false;
			return;
		}

		const generation = ++searchGeneration;
		activeRequest?.abort();
		const controller = new AbortController();
		activeRequest = controller;
		lastSearch = term;
		searchLoading = true;
		try {
			const res = await apiRequest<SemanticSearchResponse>(
				`/api/v1/semantic/search?q=${encodeURIComponent(term)}&mode=hybrid&limit=20`,
				{ signal: controller.signal }
			);
			if (generation !== searchGeneration) return;
			searchResults = res.results;
		} catch {
			if (generation !== searchGeneration) return;
			searchResults = [];
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			if (generation === searchGeneration) {
				activeRequest = null;
				searchLoading = false;
			}
		}
	}

	async function jumpToSearchResult(result: TranscriptSearchResult) {
		if (player.current?.id === result.episode_id) {
			seekTo(result.start_time);
			return;
		}
		try {
			const episode = await apiRequest<Episode>(`/api/v1/episodes/${result.episode_id}`);
			playEpisode(episode, result.start_time);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}

	async function queueSearchResult(result: TranscriptSearchResult) {
		try {
			await apiRequest('/api/v1/queue', {
				method: 'POST',
				body: JSON.stringify({ episode_id: result.episode_id, mode: 'append' })
			});
			toast(t.bookmarks.queued);
			onQueued();
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}
</script>

<form
	class="flex items-center gap-2"
	onsubmit={(event) => {
		event.preventDefault();
		void runPlayerSearch();
	}}
>
	<Input bind:value={searchQuery} placeholder={t.search.placeholder} aria-label={t.search.placeholder} />
	<Button type="submit" size="sm" variant="secondary" disabled={searchLoading}>
		{searchLoading ? t.search.searching : t.search.button}
	</Button>
</form>
{#if !lastSearch}
	<p class="py-6 text-sm text-muted-foreground">{t.search.prompt}</p>
{:else}
	{#if matchingChapters.length > 0}
		<div class="flex flex-col gap-1">
			<h3 class="text-xs font-medium text-muted-foreground">{t.player.tabChapters}</h3>
			<ul class="divide-y divide-border border-y border-border">
				{#each matchingChapters as chapter (chapter.start_time)}
					<li>
						<button
							type="button"
							onclick={() => seekTo(chapter.start_time)}
							class="flex w-full items-center justify-between gap-3 py-2.5 text-start text-sm transition-colors hover:bg-muted/40"
						>
							<span class="truncate">{chapter.title}</span>
							<span class="shrink-0 font-mono text-xs text-primary tabular-nums">
								{formatDuration(chapter.start_time)}
							</span>
						</button>
					</li>
				{/each}
			</ul>
		</div>
	{/if}
	{#if searchLoading}
		<p class="py-4 text-sm text-muted-foreground">{t.search.searching}</p>
	{:else if searchResults.length === 0 && matchingChapters.length === 0}
		<Empty.Root class="border-0 p-4">
			<Empty.Header>
				<Empty.Title>{t.search.empty}</Empty.Title>
			</Empty.Header>
		</Empty.Root>
	{:else if searchResults.length > 0}
		<ul class="divide-y divide-border border-y border-border">
			{#each searchResults as result (`${result.episode_id}-${result.start_time}-${result.snippet}`)}
				<li class="flex items-start justify-between gap-2 py-2.5">
					<button
						type="button"
						onclick={() => void jumpToSearchResult(result)}
						class="flex min-w-0 flex-1 flex-col gap-1 text-start"
					>
						<span class="flex min-w-0 items-center gap-2 text-xs text-muted-foreground">
							<span class="shrink-0 rounded px-1 font-mono text-primary tabular-nums">
								{formatDuration(result.start_time)}
							</span>
							<span class="truncate">{result.episode_title}</span>
						</span>
						<span class="line-clamp-2 text-sm leading-5 text-foreground/90">{result.snippet}</span>
					</button>
					<Button
						size="icon-xs"
						variant="ghost"
						onclick={() => void queueSearchResult(result)}
						aria-label={t.bookmarks.addToQueue}
						title={t.bookmarks.addToQueue}
					>
						<PlusIcon />
					</Button>
				</li>
			{/each}
		</ul>
	{/if}
{/if}
