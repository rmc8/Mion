<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { Badge } from '$lib/components/ui/badge';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequestWithTotal,
		type TranscriptSearchResult
	} from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import SearchIcon from '@lucide/svelte/icons/search';

	const t = $derived(messages());

	let query = $state('');
	let results = $state<TranscriptSearchResult[]>([]);
	let total = $state(0);
	let loading = $state(false);
	let searched = $state(false);
	let error = $state<string | null>(null);

	async function runSearch(term: string = query) {
		const trimmed = term.trim();
		query = trimmed;
		error = null;
		if (!trimmed) {
			results = [];
			total = 0;
			searched = false;
			return;
		}
		loading = true;
		searched = true;
		try {
			const res = await apiRequestWithTotal<TranscriptSearchResult[]>(
				`/api/v1/transcripts/search?q=${encodeURIComponent(trimmed)}&limit=50`
			);
			results = res.data;
			total = res.total;
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			results = [];
			total = 0;
		} finally {
			loading = false;
		}
	}

	function submit(event: SubmitEvent) {
		event.preventDefault();
		void runSearch();
	}

	onMount(() => {
		const initial = page.url.searchParams.get('q');
		if (initial) {
			query = initial;
			void runSearch(initial);
		}
	});
</script>

<div class="flex flex-col gap-6">
	<header class="flex flex-col gap-1">
		<h1 class="text-2xl font-semibold tracking-tight">{t.search.title}</h1>
		<p class="text-sm text-muted-foreground">{t.search.subtitle}</p>
	</header>

	<form class="flex flex-col gap-2 sm:flex-row" onsubmit={submit}>
		<Input
			bind:value={query}
			placeholder={t.search.placeholder}
			aria-label={t.search.placeholder}
			class="flex-1"
		/>
		<Button type="submit" disabled={loading}>
			<SearchIcon data-icon="inline-start" />
			{loading ? t.search.searching : t.search.button}
		</Button>
	</form>

	{#if error}
		<p class="text-sm text-destructive">{error}</p>
	{:else if loading}
		<div class="flex flex-col gap-4">
			{#each Array(3) as _, index (index)}
				<div class="flex flex-col gap-2 border-b border-border pb-4">
					<Skeleton class="h-4 w-1/3" />
					<Skeleton class="h-4 w-full" />
					<Skeleton class="h-4 w-2/3" />
				</div>
			{/each}
		</div>
	{:else if searched}
		<p class="text-sm text-muted-foreground">{total} {t.search.resultsCount}</p>
		{#if results.length === 0}
			<p class="text-sm text-muted-foreground">{t.search.empty}</p>
		{:else}
			<div class="flex flex-col divide-y divide-border border-y border-border">
				{#each results as result (result.episode_id)}
					<a
						href={withBase(`/episodes/${result.episode_id}`)}
						class="flex gap-4 py-4 transition-colors hover:bg-muted/40"
					>
						{#if result.image_url}
							<img
								src={result.image_url}
								alt=""
								loading="lazy"
								decoding="async"
								class="size-16 shrink-0 rounded-md object-cover"
							/>
						{:else}
							<div class="size-16 shrink-0 rounded-md bg-secondary"></div>
						{/if}
						<div class="flex min-w-0 flex-1 flex-col gap-1">
							<div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
								{#if result.podcast_title}
									<span class="truncate">{result.podcast_title}</span>
								{/if}
								{#if result.published_at}
									<span class="tabular-nums">{formatDate(result.published_at, i18n.locale)}</span>
								{/if}
								<Badge variant="secondary" class="font-mono tabular-nums">
									{formatDuration(result.start_time)}
								</Badge>
							</div>
							<span class="truncate text-sm font-medium">{result.episode_title}</span>
							<p class="whitespace-pre-wrap break-words text-sm leading-6 text-foreground/80">
								{result.snippet}
							</p>
						</div>
					</a>
				{/each}
			</div>
		{/if}
	{:else}
		<p class="text-sm text-muted-foreground">{t.search.prompt}</p>
	{/if}
</div>
