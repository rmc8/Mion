<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { Badge } from '$lib/components/ui/badge';
	import * as Empty from '$lib/components/ui/empty';
	import * as Card from '$lib/components/ui/card';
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
		type SemanticAskResponse,
		type SemanticSearchResponse,
		type TranscriptSearchResult
	} from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import SearchIcon from '@lucide/svelte/icons/search';
	import PlaylistPicker from '$lib/components/PlaylistPicker.svelte';

	const t = $derived(messages());

	let query = $state('');
	let mode = $state<'transcripts' | 'semantic' | 'library' | 'notes'>('transcripts');
	let totalIsExact = $state(true);
	let semanticMode = $state<'hybrid' | 'semantic' | 'keyword'>('hybrid');
	let savedName = $state('');
	let savingSearch = $state(false);
	let results = $state.raw<TranscriptSearchResult[]>([]);
	let searchMeta = $state<{ modeUsed: string; semanticAvailable: boolean; warning: string | null } | null>(null);
	let library = $state<LibrarySearchResponse | null>(null);
	let total = $state(0);
	let loading = $state(false);
	let searched = $state(false);
	let error = $state<string | null>(null);
	let askQuestion = $state('');
	let askLoading = $state(false);
	let askResult = $state<SemanticAskResponse | null>(null);
	let askError = $state<string | null>(null);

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
			if (mode === 'transcripts' || mode === 'notes') {
				const endpoint = mode === 'notes' ? '/api/v1/notes/search' : '/api/v1/transcripts/search';
				const res = await apiRequestWithTotal<TranscriptSearchResult[]>(
					`${endpoint}?q=${encodeURIComponent(trimmed)}&limit=50`
				);
				results = res.data;
				library = null;
				searchMeta = null;
				total = res.total;
				totalIsExact = true;
			} else if (mode === 'semantic') {
				const res = await apiRequest<SemanticSearchResponse>(
					`/api/v1/semantic/search?q=${encodeURIComponent(trimmed)}&mode=${semanticMode}&limit=50`
				);
				results = res.results;
				searchMeta = {
					modeUsed: res.mode_used,
					semanticAvailable: res.semantic_available,
					warning: res.warning
				};
				library = null;
				total = res.total;
				totalIsExact = res.total_is_exact ?? true;
			} else {
				const res = await apiRequest<LibrarySearchResponse>(
					`/api/v1/library/search?q=${encodeURIComponent(trimmed)}`
				);
				library = res;
				results = [];
				searchMeta = null;
				total = res.podcasts.length + res.episodes.length;
				totalIsExact = true;
			}
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			results = [];
			library = null;
			searchMeta = null;
			total = 0;
		} finally {
			loading = false;
		}
	}

	async function askLibrary(event: SubmitEvent) {
		event.preventDefault();
		const question = askQuestion.trim();
		if (!question) return;
		askLoading = true;
		askError = null;
		askResult = null;
		try {
			askResult = await apiRequest<SemanticAskResponse>('/api/v1/semantic/ask', {
				method: 'POST',
				body: JSON.stringify({ question })
			});
		} catch (err) {
			askError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			askLoading = false;
		}
	}

	function submit(event: SubmitEvent) {
		event.preventDefault();
		void runSearch();
	}

	function handleModeChange(next: string) {
		if (next !== 'transcripts' && next !== 'semantic' && next !== 'library' && next !== 'notes') return;
		mode = next;
		if (searched && query.trim()) {
			void runSearch();
		}
	}

	function handleSemanticModeChange(next: string) {
		if (next !== 'hybrid' && next !== 'semantic' && next !== 'keyword') return;
		semanticMode = next;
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
			{mode === 'library' ? t.search.libraryPrompt : t.search.subtitle}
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
		<ToggleGroup.Item value="semantic">{t.search.tabSemantic}</ToggleGroup.Item>
		<ToggleGroup.Item value="library">{t.search.tabLibrary}</ToggleGroup.Item>
		<ToggleGroup.Item value="notes">{t.notesSearch.tab}</ToggleGroup.Item>
	</ToggleGroup.Root>

	<form class="flex flex-col gap-2 sm:flex-row" onsubmit={submit}>
		<Input
			bind:value={query}
			placeholder={mode === 'notes' ? t.notesSearch.placeholder : mode === 'library' ? t.search.libraryPlaceholder : t.search.placeholder}
			aria-label={mode === 'notes' ? t.notesSearch.placeholder : mode === 'library' ? t.search.libraryPlaceholder : t.search.placeholder}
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

	{#if mode === 'semantic'}
		<div class="flex flex-wrap items-center gap-2">
			<ToggleGroup.Root
				type="single"
				variant="outline"
				size="sm"
				value={semanticMode}
				onValueChange={handleSemanticModeChange}
				aria-label={t.search.tabSemantic}
			>
				<ToggleGroup.Item value="hybrid">{t.search.modeHybrid}</ToggleGroup.Item>
				<ToggleGroup.Item value="semantic">{t.search.modeSemantic}</ToggleGroup.Item>
				<ToggleGroup.Item value="keyword">{t.search.modeKeyword}</ToggleGroup.Item>
			</ToggleGroup.Root>
		</div>
		<Card.Root class="max-w-3xl gap-3 p-4">
			<h2 class="text-sm font-medium">{t.search.askTitle}</h2>
			<form class="flex flex-col gap-2 sm:flex-row" onsubmit={askLibrary}>
				<Input
					bind:value={askQuestion}
					placeholder={t.search.askPlaceholder}
					aria-label={t.search.askPlaceholder}
					class="flex-1"
				/>
				<Button type="submit" disabled={askLoading || !askQuestion.trim()}>
					{askLoading ? t.search.searching : t.search.askButton}
				</Button>
			</form>
			{#if askError}
				<p class="text-sm text-destructive">{askError}</p>
			{/if}
			{#if askResult}
				{#if askResult.answer}
					<p class="whitespace-pre-wrap text-sm leading-relaxed">{askResult.answer}</p>
				{:else}
					<p class="text-sm text-muted-foreground">{t.search.askNoContext}</p>
				{/if}
				{#if askResult.citations.length > 0}
					<ul class="flex flex-col divide-y divide-border border-t border-border">
						{#each askResult.citations as citation (citation.index)}
							<li class="py-2 text-xs">
								<a
									href={withBase(`/episodes/${citation.episode_id}?t=${Math.floor(citation.start_time)}`)}
									class="font-medium hover:underline"
								>
									[{citation.index}] {citation.podcast_title} — {citation.episode_title} · {formatDuration(citation.start_time)}
								</a>
								<p class="mt-1 line-clamp-2 text-muted-foreground">{citation.snippet}</p>
							</li>
						{/each}
					</ul>
				{/if}
			{/if}
		</Card.Root>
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
		{#if mode === 'transcripts' || mode === 'semantic' || mode === 'notes'}
			{#if searchMeta?.warning}
				<p class="text-xs text-muted-foreground" title={searchMeta.warning}>
					{t.search.semanticFallback}
				</p>
			{/if}
			{#if mode === 'semantic' && searchMeta && !searchMeta.semanticAvailable}
				<p class="text-xs text-muted-foreground">
					{t.searchExtras.semanticNotReady}
					<a href={withBase('/settings')} class="underline">{t.nav.settings}</a>
				</p>
			{/if}
			<p class="text-sm text-muted-foreground">{total}{totalIsExact ? '' : '+'} {t.search.resultsCount}</p>
			{#if results.length === 0}
				<Empty.Root class="border-0 p-4">
					<Empty.Header>
						<Empty.Title>{t.search.empty}</Empty.Title>
					</Empty.Header>
					<Empty.Content>
						<Button href={withBase('/discover')} size="sm" variant="outline">{t.nav.discover}</Button>
					</Empty.Content>
				</Empty.Root>
			{:else}
				<div class="flex flex-col divide-y divide-border border-y border-border">
					{#each results as result, index (`${result.episode_id}-${index}`)}
							<div class="flex items-start gap-2 py-4">
							<a
							href={withBase(`/episodes/${result.episode_id}`)}
							class="flex min-w-0 flex-1 gap-4 py-4 transition-colors hover:bg-muted/40"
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
									{#if result.source}
										<Badge variant="outline">{result.source}</Badge>
									{/if}
								</div>
								<span class="truncate text-sm font-medium">{result.episode_title}</span>
								<p class="whitespace-pre-wrap break-words text-sm leading-6 text-foreground/80">
									{result.snippet}
								</p>
							</div>
						</a>
							<PlaylistPicker episodeId={result.episode_id} compact />
							</div>
					{/each}
				</div>
			{/if}
		{:else if library}
			{#if library.podcasts.length === 0 && library.episodes.length === 0}
				<Empty.Root class="border-0 p-4">
					<Empty.Header>
						<Empty.Title>{t.search.libraryEmpty}</Empty.Title>
					</Empty.Header>
					<Empty.Content class="flex-row justify-center gap-2">
						<Button href={withBase('/discover')} size="sm" variant="outline">{t.nav.discover}</Button>
						<Button href={withBase('/settings?section=storage')} size="sm" variant="ghost">
							{t.settings.opmlImport}
						</Button>
					</Empty.Content>
				</Empty.Root>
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
									<div class="flex items-start gap-2 py-3">
									<a
									href={withBase(`/episodes/${episode.id}`)}
									class="flex min-w-0 flex-1 gap-4 py-3 transition-colors hover:bg-muted/40"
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
									<PlaylistPicker episodeId={episode.id} compact />
									</div>
							{/each}
						</div>
					</section>
				{/if}
			{/if}
		{/if}
	{:else}
		<p class="text-sm text-muted-foreground">
			{mode === 'notes' ? t.notesSearch.prompt : mode === 'library' ? t.search.libraryPrompt : t.search.prompt}
		</p>
	{/if}
</div>
