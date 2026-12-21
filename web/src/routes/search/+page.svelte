<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { Badge } from '$lib/components/ui/badge';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import * as ToggleGroup from '$lib/components/ui/toggle-group';
	import { toast } from 'svelte-sonner';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		apiRequestWithTotal,
		type LibrarySearchResponse,
		type TranscriptSearchResult
	} from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import SearchIcon from '@lucide/svelte/icons/search';

	const t = $derived(messages());

	let query = $state('');
	let mode = $state<'transcripts' | 'library'>('transcripts');
	let savedName = $state('');
	let savingSearch = $state(false);
	let results = $state<TranscriptSearchResult[]>([]);
	let library = $state<LibrarySearchResponse | null>(null);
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
			library = null;
			total = 0;
			searched = false;
			return;
		}
		loading = true;
		searched = true;
		try {
			if (mode === 'transcripts') {
				const res = await apiRequestWithTotal<TranscriptSearchResult[]>(
					`/api/v1/transcripts/search?q=${encodeURIComponent(trimmed)}&limit=50`
				);
				results = res.data;
				library = null;
				total = res.total;
			} else {
				const res = await apiRequest<LibrarySearchResponse>(
					`/api/v1/library/search?q=${encodeURIComponent(trimmed)}`
				);
				library = res;
				results = [];
				total = res.podcasts.length + res.episodes.length;
			}
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			results = [];
			library = null;
			total = 0;
		} finally {
			loading = false;
		}
	}

	function submit(event: SubmitEvent) {
		event.preventDefault();
		void runSearch();
	}

	function handleModeChange(next: string) {
		if (next !== 'transcripts' && next !== 'library') return;
		mode = next;
		if (searched && query.trim()) {
			void runSearch();
		}
	}

	async function saveSearch() {
		const term = query.trim();
		if (!term) return;
		const name = savedName.trim() || term;
		savingSearch = true;
		try {
			await apiRequest('/api/v1/saved-searches', {
				method: 'POST',
				body: JSON.stringify({ name, query: term })
			});
			savedName = '';
			toast(t.playlists.savedSearchSaved);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			savingSearch = false;
		}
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
		<h1 class="text-2xl font-semibold tracking-tight">{t.nav.search}</h1>
		<p class="text-sm text-muted-foreground">
			{mode === 'transcripts' ? t.search.subtitle : t.search.libraryPrompt}
		</p>
	</header>

	<ToggleGroup.Root
		type="single"
		variant="outline"
		size="sm"
		value={mode}
		onValueChange={handleModeChange}
		class="w-fit"
		aria-label={t.nav.search}
	>
		<ToggleGroup.Item value="transcripts">{t.search.tabTranscripts}</ToggleGroup.Item>
		<ToggleGroup.Item value="library">{t.search.tabLibrary}</ToggleGroup.Item>
	</ToggleGroup.Root>

	<form class="flex flex-col gap-2 sm:flex-row" onsubmit={submit}>
		<Input
			bind:value={query}
			placeholder={mode === 'transcripts' ? t.search.placeholder : t.search.libraryPlaceholder}
			aria-label={mode === 'transcripts' ? t.search.placeholder : t.search.libraryPlaceholder}
			class="flex-1"
		/>
		<Button type="submit" disabled={loading}>
			<SearchIcon data-icon="inline-start" />
			{loading ? t.search.searching : t.search.button}
		</Button>
	</form>

	{#if mode === 'library'}
		<form class="flex max-w-md flex-col gap-2 sm:flex-row" onsubmit={(event) => { event.preventDefault(); void saveSearch(); }}>
			<Input
				bind:value={savedName}
				placeholder={t.playlists.searchNamePlaceholder}
				aria-label={t.playlists.searchNamePlaceholder}
			/>
			<Button type="submit" variant="outline" disabled={savingSearch || !query.trim()}>
				{t.playlists.saveSearch}
			</Button>
		</form>
	{/if}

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
		{#if mode === 'transcripts'}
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
		{:else if library}
			{#if library.podcasts.length === 0 && library.episodes.length === 0}
				<p class="text-sm text-muted-foreground">{t.search.libraryEmpty}</p>
			{:else}
				{#if library.podcasts.length > 0}
					<section class="flex flex-col gap-2">
						<h2 class="text-sm font-medium text-muted-foreground">{t.search.podcasts}</h2>
						<div class="flex flex-col divide-y divide-border border-y border-border">
							{#each library.podcasts as podcast (podcast.id)}
								<a
									href={withBase(`/podcasts/${podcast.id}`)}
									class="flex gap-4 py-3 transition-colors hover:bg-muted/40"
								>
									{#if podcast.image_url}
										<img
											src={podcast.image_url}
											alt=""
											loading="lazy"
											decoding="async"
											class="size-12 shrink-0 rounded-md object-cover"
										/>
									{:else}
										<div class="size-12 shrink-0 rounded-md bg-secondary"></div>
									{/if}
									<div class="flex min-w-0 flex-1 flex-col gap-0.5">
										<span class="truncate text-sm font-medium">{podcast.title}</span>
										{#if podcast.author}
											<span class="truncate text-xs text-muted-foreground">{podcast.author}</span>
										{/if}
										{#if podcast.description_plain}
											<span class="line-clamp-1 text-xs text-muted-foreground">
												{podcast.description_plain}
											</span>
										{/if}
									</div>
								</a>
							{/each}
						</div>
					</section>
				{/if}
				{#if library.episodes.length > 0}
					<section class="flex flex-col gap-2">
						<h2 class="text-sm font-medium text-muted-foreground">{t.search.episodes}</h2>
						<div class="flex flex-col divide-y divide-border border-y border-border">
							{#each library.episodes as episode (episode.id)}
								<a
									href={withBase(`/episodes/${episode.id}`)}
									class="flex gap-4 py-3 transition-colors hover:bg-muted/40"
								>
									{#if episode.image_url}
										<img
											src={episode.image_url}
											alt=""
											loading="lazy"
											decoding="async"
											class="size-12 shrink-0 rounded-md object-cover"
										/>
									{:else}
										<div class="size-12 shrink-0 rounded-md bg-secondary"></div>
									{/if}
									<div class="flex min-w-0 flex-1 flex-col gap-1">
										<div class="flex flex-wrap items-center gap-2 text-xs text-muted-foreground">
											{#if episode.podcast_title}
												<span class="truncate">{episode.podcast_title}</span>
											{/if}
											{#if episode.published_at}
												<span class="tabular-nums">{formatDate(episode.published_at, i18n.locale)}</span>
											{/if}
											{#if episode.duration_seconds}
												<span class="tabular-nums">{formatDuration(episode.duration_seconds)}</span>
											{/if}
										</div>
										<span class="truncate text-sm font-medium">{episode.title}</span>
										{#if episode.description_plain}
											<span class="line-clamp-2 text-xs text-muted-foreground">
												{episode.description_plain}
											</span>
										{/if}
									</div>
								</a>
							{/each}
						</div>
					</section>
				{/if}
			{/if}
		{/if}
	{:else}
		<p class="text-sm text-muted-foreground">
			{mode === 'transcripts' ? t.search.prompt : t.search.libraryPrompt}
		</p>
	{/if}
</div>
