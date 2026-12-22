<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import * as Tabs from '$lib/components/ui/tabs';
	import * as Popover from '$lib/components/ui/popover';
	import * as Command from '$lib/components/ui/command';
	import * as Select from '$lib/components/ui/select';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Textarea } from '$lib/components/ui/textarea';
	import { Badge } from '$lib/components/ui/badge';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import { getCountryOptions } from '$lib/utils/countries';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		type Podcast,
		type PodcastChartItem,
		type PodcastChartsResponse,
		type LocalUploadResponse,
		type PodcastPreviewResponse,
		type PodcastSearchResponse,
		type PodcastSearchResult
	} from '$lib/api/client.svelte';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import SearchIcon from '@lucide/svelte/icons/search';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ChevronsUpDownIcon from '@lucide/svelte/icons/chevrons-up-down';

	const t = $derived(messages());

	const PAGE_SIZE = 10;
	const countries = $derived(getCountryOptions(i18n.locale));
	const LANGS = [
		{ code: 'ja_jp', label: '日本語' },
		{ code: 'en_us', label: 'English (US)' },
		{ code: 'en_gb', label: 'English (UK)' },
		{ code: 'de_de', label: 'Deutsch' },
		{ code: 'fr_fr', label: 'Français' },
		{ code: 'es_es', label: 'Español' },
		{ code: 'ko_kr', label: '한국어' },
		{ code: 'zh_tw', label: '繁體中文' },
		{ code: 'zh_cn', label: '简体中文' },
		{ code: 'pt_br', label: 'Português (BR)' },
		{ code: 'it_it', label: 'Italiano' }
	];

	let subscribedByUrl = $state<Map<string, number>>(new Map());
	const subscribedUrls = $derived(new Set(subscribedByUrl.keys()));
	let previewOpen = $state(false);
	let previewLoading = $state(false);
	let previewError = $state<string | null>(null);
	let previewData = $state<PodcastPreviewResponse | null>(null);
	let previewSeed = $state<{ title: string; author: string | null; image_url: string | null; rss_url: string } | null>(null);
	const previewSubscribedId = $derived(
		previewSeed
			? (subscribedByUrl.get(previewData?.rss_url ?? previewSeed.rss_url) ??
				subscribedByUrl.get(previewSeed.rss_url) ??
				null)
			: null
	);
	let rssUrl = $state('');
	let searchQuery = $state('');
	let country = $state('JP');
	let countryOpen = $state(false);
	let lang = $state('ja_jp');

	const selectedCountry = $derived(
		countries.find((item) => item.code === country) ?? countries[0]
	);
	const selectedLang = $derived(
		LANGS.find((item) => item.code === lang) ?? LANGS[0]
	);

	let activeTab = $state('search');
	const canManageLibrary = $derived(
		authStore.user?.role === 'admin' || authStore.user?.role === 'manager'
	);
	let localPodcasts = $state<Podcast[]>([]);
	let localTarget = $state('new');
	const selectedLocalTargetLabel = $derived(
		localTarget === 'new'
			? t.local.newPodcast
			: (localPodcasts.find((podcast) => String(podcast.id) === localTarget)?.title ??
				t.local.newPodcast)
	);
	let localTitle = $state('');
	let localAuthor = $state('');
	let localDescription = $state('');
	let localFiles = $state<File[]>([]);
	let localUploading = $state(false);
	let localError = $state<string | null>(null);
	let localUploadedId = $state<number | null>(null);
	let localFileInput = $state<HTMLInputElement | null>(null);
	let localFolderInput = $state<HTMLInputElement | null>(null);
	let charts = $state<PodcastChartItem[]>([]);
	let chartsLoading = $state(false);
	let chartsKey = $state<string | null>(null);
	let chartsError = $state<string | null>(null);
	let chartGenre = $state('all');
	let chartLimit = $state('20');

	const CHART_GENRES = [
		{ id: '1301', ja: 'アート', en: 'Arts' },
		{ id: '1321', ja: 'ビジネス', en: 'Business' },
		{ id: '1303', ja: 'コメディ', en: 'Comedy' },
		{ id: '1304', ja: '教育', en: 'Education' },
		{ id: '1483', ja: 'フィクション', en: 'Fiction' },
		{ id: '1511', ja: '政治', en: 'Government' },
		{ id: '1512', ja: '健康・フィットネス', en: 'Health & Fitness' },
		{ id: '1487', ja: '歴史', en: 'History' },
		{ id: '1305', ja: 'キッズ・ファミリー', en: 'Kids & Family' },
		{ id: '1302', ja: 'レジャー', en: 'Leisure' },
		{ id: '1310', ja: '音楽', en: 'Music' },
		{ id: '1489', ja: 'ニュース', en: 'News' },
		{ id: '1314', ja: '宗教・スピリチュアル', en: 'Religion & Spirituality' },
		{ id: '1533', ja: '科学', en: 'Science' },
		{ id: '1324', ja: '社会・文化', en: 'Society & Culture' },
		{ id: '1545', ja: 'スポーツ', en: 'Sports' },
		{ id: '1318', ja: 'テクノロジー', en: 'Technology' },
		{ id: '1488', ja: '実録犯罪', en: 'True Crime' },
		{ id: '1309', ja: 'TV・映画', en: 'TV & Film' }
	];
	const CHART_LIMITS = ['20', '50', '100'];

	const genreOptions = $derived([
		{ value: 'all', label: t.podcasts.allGenres },
		...CHART_GENRES.map((g) => ({ value: g.id, label: i18n.locale === 'ja' ? g.ja : g.en }))
	]);
	const selectedGenreLabel = $derived(
		genreOptions.find((g) => g.value === chartGenre)?.label ?? t.podcasts.allGenres
	);

	function currentChartsKey(targetCountry = country, genre = chartGenre, limit = chartLimit): string {
		return `${targetCountry}:${genre}:${limit}`;
	}

	function selectCountry(code: string) {
		country = code;
		countryOpen = false;
		if (activeTab === 'charts' && chartsKey !== currentChartsKey(code)) {
			void loadCharts(code, chartGenre, chartLimit);
		}
	}

	async function loadCharts(targetCountry = country, genre = chartGenre, limit = chartLimit) {
		if (!authStore.token) return;
		chartsError = null;
		chartsLoading = true;
		try {
			const params = new URLSearchParams({
				country: targetCountry,
				limit
			});
			if (genre !== 'all') {
				params.set('genre', genre);
			}
			const res = await apiRequest<PodcastChartsResponse>(`/api/v1/podcasts/top?${params.toString()}`);
			charts = res.results;
			chartsKey = currentChartsKey(targetCountry, genre, limit);
		} catch (err) {
			chartsError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			charts = [];
		} finally {
			chartsLoading = false;
		}
	}

	function handleTabChange(next: string) {
		activeTab = next;
		if (next === 'charts' && chartsKey !== currentChartsKey() && !chartsLoading) {
			void loadCharts();
		}
	}
	let searchResults = $state<PodcastSearchResult[]>([]);
	let searchPage = $state(1);
	let hasMore = $state(false);
	let searching = $state(false);
	let hasSearched = $state(false);
	let error = $state<string | null>(null);
	let piEnabled = $state(false);
	let piQuery = $state('');
	let piResults = $state<PodcastSearchResult[]>([]);
	let piSearching = $state(false);
	let piHasSearched = $state(false);
	let piError = $state<string | null>(null);

	async function loadPodcastIndexConfig() {
		if (!authStore.token) return;
		try {
			const res = await apiRequest<{ enabled: boolean }>('/api/v1/podcasts/podcastindex/config');
			piEnabled = res.enabled;
		} catch {
			piEnabled = false;
		}
	}

	async function runPodcastIndexSearch() {
		if (!piQuery.trim()) return;
		piError = null;
		piSearching = true;
		piHasSearched = true;
		try {
			const params = new URLSearchParams({ q: piQuery.trim(), limit: '20' });
			piResults = await apiRequest<PodcastSearchResult[]>(`/api/v1/podcasts/podcastindex/search?${params}`);
		} catch (err) {
			piError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			piResults = [];
		} finally {
			piSearching = false;
		}
	}

	async function loadSubscriptions() {
		if (!authStore.token) return;
		try {
			const pods = await apiRequest<Podcast[]>('/api/v1/podcasts');
			subscribedByUrl = new Map(pods.map((p) => [p.rss_url, p.id]));
			localPodcasts = pods.filter((p) => p.is_local);
		} catch {
			// keep empty map on error
		}
	}

	function addLocalFiles(files: FileList | null) {
		if (!files || files.length === 0) return;
		localFiles = [...localFiles, ...Array.from(files)];
		localError = null;
	}

	async function uploadLocal() {
		if (localFiles.length === 0 || localUploading) return;
		localUploading = true;
		localError = null;
		try {
			const form = new FormData();
			if (localTarget === 'new') {
				if (localTitle.trim()) form.append('title', localTitle.trim());
				if (localAuthor.trim()) form.append('author', localAuthor.trim());
				if (localDescription.trim()) form.append('description', localDescription.trim());
			} else {
				form.append('podcast_id', localTarget);
			}
			for (const file of localFiles) form.append('files[]', file, file.name);
			const res = await apiRequest<LocalUploadResponse>('/api/v1/local/episodes', {
				method: 'POST',
				body: form
			});
			localUploadedId = res.podcast_id;
			localTarget = String(res.podcast_id);
			localTitle = '';
			localAuthor = '';
			localDescription = '';
			localFiles = [];
			if (localFileInput) localFileInput.value = '';
			if (localFolderInput) localFolderInput.value = '';
			toast(t.local.uploaded);
			await loadSubscriptions();
		} catch (err) {
			localError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			toast.error(localError);
		} finally {
			localUploading = false;
		}
	}

	async function openPreview(item: {
		title: string;
		author: string | null;
		image_url: string | null;
		rss_url: string;
	}) {
		previewSeed = item;
		previewData = null;
		previewError = null;
		previewOpen = true;
		previewLoading = true;
		try {
			previewData = await apiRequest<PodcastPreviewResponse>(
				`/api/v1/podcasts/preview?rss_url=${encodeURIComponent(item.rss_url)}`
			);
		} catch (err) {
			previewError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			previewLoading = false;
		}
	}

	async function runSearch(targetPage: number) {
		if (!searchQuery.trim()) return;
		error = null;
		searching = true;
		hasSearched = true;
		try {
			const params = new URLSearchParams({
				q: searchQuery.trim(),
				country,
				lang,
				page: String(targetPage),
				page_size: String(PAGE_SIZE)
			});
			const res = await apiRequest<PodcastSearchResponse>(`/api/v1/podcasts/search?${params}`);
			searchResults = res.results;
			searchPage = res.page;
			hasMore = res.has_more;
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			searching = false;
		}
	}

	async function unsubscribeByUrl(url: string) {
		const id = subscribedByUrl.get(url);
		if (!id) return;
		error = null;
		try {
			await apiRequest(`/api/v1/subscriptions/${id}`, { method: 'DELETE' });
			await loadSubscriptions();
			toast(t.podcasts.unsubscribed, {
				action: {
					label: t.podcasts.undo,
					onClick: () => {
						void subscribeUrl(url);
					}
				}
			});
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function subscribeUrl(url: string) {
		error = null;
		try {
			await apiRequest<Podcast>('/api/v1/podcasts', {
				method: 'POST',
				body: JSON.stringify({ rss_url: url })
			});
			rssUrl = '';
			await loadSubscriptions();
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	onMount(() => {
		void loadSubscriptions();
		void loadPodcastIndexConfig();
	});
</script>

{#snippet countryPicker()}
	<Popover.Root bind:open={countryOpen}>
		<Popover.Trigger>
			{#snippet child({ props })}
				<Button
					{...props}
					variant="outline"
					role="combobox"
					aria-expanded={countryOpen}
					aria-label={t.podcasts.country}
					class="w-full justify-between font-normal sm:w-52"
				>
					<span class="truncate">{selectedCountry?.label ?? country}</span>
					<ChevronsUpDownIcon data-icon="inline-end" />
				</Button>
			{/snippet}
		</Popover.Trigger>
		<Popover.Content align="start" class="w-64 p-0">
			<Command.Root>
				<Command.Input placeholder={t.podcasts.searchCountryPlaceholder} />
				<Command.List class="max-h-64">
					<Command.Empty>{t.podcasts.noCountriesFound}</Command.Empty>
					<Command.Group>
						{#each countries as item (item.code)}
							<Command.Item
								value={item.searchText}
								onSelect={() => selectCountry(item.code)}
								class="justify-between"
							>
								<span class="truncate">
									<span class="font-mono text-muted-foreground">{item.code}</span>
									<span class="mx-1 text-muted-foreground">·</span>
									<span>{item.name}</span>
								</span>
								{#if item.code === country}
									<CheckIcon />
								{/if}
							</Command.Item>
						{/each}
					</Command.Group>
				</Command.List>
			</Command.Root>
		</Popover.Content>
	</Popover.Root>
{/snippet}

<div class="flex flex-col gap-8 pb-24">
	<div class="flex flex-col gap-1 border-b border-border pb-4">
		<h1 class="text-2xl font-semibold tracking-tight">{t.podcasts.discoverTitle}</h1>
		<p class="text-sm text-muted-foreground">{t.podcasts.discoverSubtitle}</p>
	</div>

	<Tabs.Root value={activeTab} onValueChange={handleTabChange} class="flex flex-col gap-4">
		<Tabs.List class="w-fit">
			<Tabs.Trigger value="search">{t.podcasts.tabSearch}</Tabs.Trigger>
			<Tabs.Trigger value="charts">{t.podcasts.tabCharts}</Tabs.Trigger>
			<Tabs.Trigger value="rss">{t.podcasts.tabRss}</Tabs.Trigger>
			{#if piEnabled}
				<Tabs.Trigger value="podcastindex">{t.podcasts.tabPodcastIndex}</Tabs.Trigger>
			{/if}
			{#if canManageLibrary}
				<Tabs.Trigger value="local">{t.local.tab}</Tabs.Trigger>
			{/if}
		</Tabs.List>

		<Tabs.Content value="search" class="flex flex-col gap-4">
			<form
				class="flex flex-col gap-2 sm:flex-row sm:items-center"
				onsubmit={(event) => {
					event.preventDefault();
					void runSearch(1);
				}}
			>
				<Input
					bind:value={searchQuery}
					placeholder={t.podcasts.searchPlaceholder}
					class="sm:max-w-sm"
					required
				/>
				{@render countryPicker()}

				<Select.Root type="single" bind:value={lang}>
					<Select.Trigger class="w-full sm:w-40" aria-label={t.podcasts.language}>
						{selectedLang?.label ?? lang}
					</Select.Trigger>
					<Select.Content>
						<Select.Group>
							{#each LANGS as item (item.code)}
								<Select.Item value={item.code} label={item.label} />
							{/each}
						</Select.Group>
					</Select.Content>
				</Select.Root>
				<Button type="submit" disabled={searching}>
					<SearchIcon data-icon="inline-start" />
					{searching ? t.podcasts.searching : t.podcasts.searchButton}
				</Button>
			</form>

			{#if error}
				<p class="text-sm text-destructive">{error}</p>
			{/if}

			{#if hasSearched && !searching && searchResults.length === 0}
				<p class="border-t border-border py-8 text-sm text-muted-foreground">{t.podcasts.noResults}</p>
			{:else if searchResults.length > 0}
				<ul class="divide-y divide-border border-y border-border">
					{#each searchResults as item (item.rss_url)}
						<li class="flex items-center justify-between gap-4 py-3">
							<button
								type="button"
								onclick={() =>
									void openPreview({
										title: item.title,
										author: item.author,
										image_url: item.image_url,
										rss_url: item.rss_url
									})}
								class="flex min-w-0 flex-1 items-center gap-3 text-start hover:opacity-85"
							>
								{#if item.image_url}
									<img
										src={item.image_url}
										alt=""
										loading="lazy"
										decoding="async"
										class="size-12 shrink-0 rounded-md object-cover"
									/>
								{:else}
									<div class="size-12 shrink-0 rounded-md bg-secondary"></div>
								{/if}
								<div class="flex min-w-0 flex-col gap-0.5">
									<span class="truncate text-sm font-medium">{item.title}</span>
									<span class="truncate text-xs text-muted-foreground">
										{item.author ?? item.rss_url}
										{#if item.genre} · {item.genre}{/if}
									</span>
								</div>
							</button>
							{#if subscribedUrls.has(item.rss_url)}
								<Button
									size="sm"
									variant="secondary"
									class="min-w-20"
									onclick={() => void unsubscribeByUrl(item.rss_url)}
									title={t.podcasts.unsubscribe}
								>
									{t.podcasts.unsubscribe}
								</Button>
							{:else}
								<Button
									size="sm"
									variant="outline"
									class="min-w-20"
									onclick={() => void subscribeUrl(item.rss_url)}
								>
									<PlusIcon data-icon="inline-start" />
									{t.podcasts.addButton}
								</Button>
							{/if}
						</li>
					{/each}
				</ul>

				<div class="flex items-center justify-end gap-2">
					<Button
						size="sm"
						variant="outline"
						disabled={searchPage <= 1 || searching}
						onclick={() => void runSearch(searchPage - 1)}
					>
						{t.podcasts.prevPage}
					</Button>
					<span class="min-w-8 text-center font-mono text-xs text-muted-foreground tabular-nums">
						{searchPage}
					</span>
					<Button
						size="sm"
						variant="outline"
						disabled={!hasMore || searching}
						onclick={() => void runSearch(searchPage + 1)}
					>
						{t.podcasts.nextPage}
					</Button>
				</div>
			{/if}
		</Tabs.Content>

		<Tabs.Content value="charts" class="flex flex-col gap-4">
			<div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
				<p class="text-sm text-muted-foreground">{t.podcasts.chartsSubtitle}</p>
				<div class="flex flex-wrap items-center gap-2">
					<div class="w-full sm:w-52">
						{@render countryPicker()}
					</div>
					<Select.Root
						type="single"
						value={chartGenre}
						onValueChange={(value) => {
							chartGenre = value;
							void loadCharts(country, value, chartLimit);
						}}
					>
						<Select.Trigger class="w-full sm:w-44" aria-label={t.podcasts.genreLabel}>
							{selectedGenreLabel}
						</Select.Trigger>
						<Select.Content>
							<Select.Group>
								{#each genreOptions as opt (opt.value)}
									<Select.Item value={opt.value} label={opt.label} />
								{/each}
							</Select.Group>
						</Select.Content>
					</Select.Root>
					<Select.Root
						type="single"
						value={chartLimit}
						onValueChange={(value) => {
							chartLimit = value;
							void loadCharts(country, chartGenre, value);
						}}
					>
						<Select.Trigger class="w-24" aria-label={t.podcasts.limitLabel}>
							Top {chartLimit}
						</Select.Trigger>
						<Select.Content>
							<Select.Group>
								{#each CHART_LIMITS as lim (lim)}
									<Select.Item value={lim} label={`Top ${lim}`} />
								{/each}
							</Select.Group>
						</Select.Content>
					</Select.Root>
				</div>
			</div>

			{#if chartsError}
				<p class="text-sm text-destructive">{chartsError}</p>
			{/if}

			{#if chartsLoading}
				<div class="flex flex-col divide-y divide-border border-y border-border">
					{#each [0, 1, 2, 3, 4] as row (row)}
						<div class="flex items-center gap-3 py-3">
							<Skeleton class="h-4 w-6" />
							<Skeleton class="size-12 rounded-md" />
							<div class="flex flex-1 flex-col gap-2">
								<Skeleton class="h-4 w-48" />
								<Skeleton class="h-3 w-32" />
							</div>
						</div>
					{/each}
				</div>
			{:else if charts.length === 0 && !chartsError}
				<p class="border-t border-border py-8 text-sm text-muted-foreground">{t.podcasts.chartsEmpty}</p>
			{:else if charts.length > 0}
				<ul class="divide-y divide-border border-y border-border">
					{#each charts as item (item.id)}
						<li class="flex items-center justify-between gap-4 py-3">
							<div class="flex min-w-0 flex-1 items-center gap-3">
								<span class="w-6 shrink-0 text-end font-mono text-xs text-muted-foreground tabular-nums">
									{item.rank}
								</span>
								{#if item.rss_url}
									<button
										type="button"
										onclick={() =>
											item.rss_url &&
											void openPreview({
												title: item.title,
												author: item.author,
												image_url: item.image_url,
												rss_url: item.rss_url
											})}
										class="flex min-w-0 flex-1 items-center gap-3 text-start hover:opacity-85"
									>
										{#if item.image_url}
											<img
												src={item.image_url}
												alt=""
												loading="lazy"
												decoding="async"
												class="size-12 shrink-0 rounded-md object-cover"
											/>
										{:else}
											<div class="size-12 shrink-0 rounded-md bg-secondary"></div>
										{/if}
										<div class="flex min-w-0 flex-col gap-0.5">
											<span class="truncate text-sm font-medium">{item.title}</span>
											<span class="truncate text-xs text-muted-foreground">
												{item.author ?? ''}
												{#if item.genre} · {item.genre}{/if}
											</span>
										</div>
									</button>
								{:else}
									{#if item.image_url}
										<img
											src={item.image_url}
											alt=""
											loading="lazy"
											decoding="async"
											class="size-12 shrink-0 rounded-md object-cover"
										/>
									{:else}
										<div class="size-12 shrink-0 rounded-md bg-secondary"></div>
									{/if}
									<div class="flex min-w-0 flex-col gap-0.5">
										<span class="truncate text-sm font-medium">{item.title}</span>
										<span class="truncate text-xs text-muted-foreground">
											{item.author ?? ''}
											{#if item.genre} · {item.genre}{/if}
										</span>
									</div>
								{/if}
							</div>
							{#if item.rss_url && subscribedUrls.has(item.rss_url)}
								<Button
									size="sm"
									variant="secondary"
									class="min-w-20"
									onclick={() => item.rss_url && void unsubscribeByUrl(item.rss_url)}
									title={t.podcasts.unsubscribe}
								>
									{t.podcasts.unsubscribe}
								</Button>
							{:else if item.rss_url}
								<Button
									size="sm"
									variant="outline"
									class="min-w-20"
									onclick={() => item.rss_url && void subscribeUrl(item.rss_url)}
								>
									<PlusIcon data-icon="inline-start" />
									{t.podcasts.addButton}
								</Button>
							{:else}
								<Badge variant="outline">{t.podcasts.noRssUrl}</Badge>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		</Tabs.Content>

		<Tabs.Content value="podcastindex" class="flex flex-col gap-4">
			<form
				class="flex max-w-xl items-center gap-2"
				onsubmit={(event) => {
					event.preventDefault();
					void runPodcastIndexSearch();
				}}
			>
				<Input bind:value={piQuery} placeholder={t.podcasts.searchPlaceholder} required />
				<Button type="submit" disabled={piSearching}>
					<SearchIcon data-icon="inline-start" />
					{piSearching ? t.podcasts.searching : t.podcasts.searchButton}
				</Button>
			</form>

			{#if piError}
				<p class="text-sm text-destructive">{piError}</p>
			{/if}

			{#if piHasSearched && !piSearching && piResults.length === 0}
				<p class="border-t border-border py-8 text-sm text-muted-foreground">{t.podcasts.noResults}</p>
			{:else if piResults.length > 0}
				<ul class="divide-y divide-border border-y border-border">
					{#each piResults as item (item.rss_url)}
						<li class="flex items-center justify-between gap-4 py-3">
							<button
								type="button"
								onclick={() =>
									void openPreview({
										title: item.title,
										author: item.author,
										image_url: item.image_url,
										rss_url: item.rss_url
									})}
								class="flex min-w-0 flex-1 items-center gap-3 text-start hover:opacity-85"
							>
								{#if item.image_url}
									<img
										src={item.image_url}
										alt=""
										loading="lazy"
										decoding="async"
										class="size-12 shrink-0 rounded-md object-cover"
									/>
								{:else}
									<div class="size-12 shrink-0 rounded-md bg-secondary"></div>
								{/if}
								<div class="flex min-w-0 flex-col gap-0.5">
									<span class="truncate text-sm font-medium">{item.title}</span>
									<span class="truncate text-xs text-muted-foreground">
										{item.author ?? item.rss_url}
										{#if item.genre} · {item.genre}{/if}
									</span>
								</div>
							</button>
							{#if subscribedUrls.has(item.rss_url)}
								<Button
									size="sm"
									variant="secondary"
									class="min-w-20"
									onclick={() => void unsubscribeByUrl(item.rss_url)}
									title={t.podcasts.unsubscribe}
								>
									{t.podcasts.unsubscribe}
								</Button>
							{:else}
								<Button
									size="sm"
									variant="outline"
									class="min-w-20"
									onclick={() => void subscribeUrl(item.rss_url)}
								>
									<PlusIcon data-icon="inline-start" />
									{t.podcasts.addButton}
								</Button>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}
		</Tabs.Content>

		<Tabs.Content value="rss" class="flex flex-col gap-4">
			<form
				class="flex max-w-xl items-center gap-2"
				onsubmit={(event) => {
					event.preventDefault();
					void subscribeUrl(rssUrl);
				}}
			>
				<Input bind:value={rssUrl} placeholder={t.podcasts.addPlaceholder} required />
				<Button type="submit">
					<PlusIcon data-icon="inline-start" />
					{t.podcasts.addButton}
				</Button>
			</form>
			<p class="text-xs text-muted-foreground">{t.podcasts.youtubeHint}</p>
			{#if error}
				<p class="text-sm text-destructive">{error}</p>
			{/if}
		</Tabs.Content>

		{#if canManageLibrary}
			<Tabs.Content value="local" class="flex flex-col gap-4">
				<p class="max-w-xl text-xs text-muted-foreground">{t.local.hint}</p>
				<form
					class="flex max-w-xl flex-col gap-3"
					onsubmit={(event) => {
						event.preventDefault();
						void uploadLocal();
					}}
				>
					<div class="flex flex-col gap-1 text-xs text-muted-foreground">
						<span>{t.local.addTo}</span>
						<Select.Root type="single" bind:value={localTarget}>
							<Select.Trigger class="w-full sm:w-64" aria-label={t.local.addTo}>
								{selectedLocalTargetLabel}
							</Select.Trigger>
							<Select.Content>
								<Select.Group>
									<Select.Item value="new" label={t.local.newPodcast} />
									{#each localPodcasts as podcast (podcast.id)}
										<Select.Item value={String(podcast.id)} label={podcast.title} />
									{/each}
								</Select.Group>
							</Select.Content>
						</Select.Root>
					</div>
					{#if localTarget === 'new'}
						<label class="flex flex-col gap-1 text-xs text-muted-foreground">
							{t.local.title}
							<Input bind:value={localTitle} />
						</label>
						<label class="flex flex-col gap-1 text-xs text-muted-foreground">
							{t.local.author}
							<Input bind:value={localAuthor} />
						</label>
						<label class="flex flex-col gap-1 text-xs text-muted-foreground">
							{t.local.description}
							<Textarea rows={3} bind:value={localDescription} />
						</label>
					{/if}
					<div class="flex flex-wrap items-center gap-2">
						<input
							bind:this={localFileInput}
							type="file"
							multiple
							accept="audio/*,video/mp4,video/webm,video/quicktime"
							class="hidden"
							onchange={(event) => addLocalFiles(event.currentTarget.files)}
						/>
						<Button type="button" size="sm" variant="outline" onclick={() => localFileInput?.click()}>
							{t.local.chooseFiles}
						</Button>
						<input
							bind:this={localFolderInput}
							type="file"
							multiple
							webkitdirectory={true}
							class="hidden"
							onchange={(event) => addLocalFiles(event.currentTarget.files)}
						/>
						<Button type="button" size="sm" variant="outline" onclick={() => localFolderInput?.click()}>
							{t.local.chooseFolder}
						</Button>
						{#if localFiles.length > 0}
							<span class="font-mono text-xs text-muted-foreground tabular-nums">
								{localFiles.length}
							</span>
						{/if}
					</div>
					{#if localFiles.length > 0}
						<ul class="max-h-40 overflow-y-auto rounded-md border border-border text-xs text-muted-foreground">
							{#each localFiles as file (file.name + file.size + file.lastModified)}
								<li class="truncate border-b border-border px-2 py-1 last:border-b-0">{file.name}</li>
							{/each}
						</ul>
					{:else}
						<p class="text-xs text-muted-foreground">{t.local.empty}</p>
					{/if}
					<div class="flex flex-wrap items-center gap-2">
						<Button type="submit" disabled={localFiles.length === 0 || localUploading}>
							{localUploading ? t.local.uploading : t.local.upload}
						</Button>
						{#if localUploadedId !== null}
							<Button
								size="sm"
								variant="secondary"
								href={withBase(`/podcasts/${localUploadedId}`)}
							>
								{t.podcasts.openShowPage}
							</Button>
						{/if}
					</div>
					{#if localError}
						<p class="text-sm text-destructive">{localError}</p>
					{/if}
				</form>
			</Tabs.Content>
		{/if}
	</Tabs.Root>

	<Dialog.Root bind:open={previewOpen}>
		<Dialog.Content class="max-h-[85vh] overflow-y-auto sm:max-w-2xl">
			<Dialog.Header>
				<div class="flex items-start gap-4">
					{#if previewData?.image_url ?? previewSeed?.image_url}
						<img
							src={previewData?.image_url ?? previewSeed?.image_url}
							alt=""
							loading="lazy"
							decoding="async"
							class="size-20 shrink-0 rounded-md object-cover"
						/>
					{:else}
						<div class="size-20 shrink-0 rounded-md bg-secondary"></div>
					{/if}
					<div class="flex min-w-0 flex-1 flex-col gap-1">
						<Dialog.Title class="leading-snug">
							{previewData?.title ?? previewSeed?.title ?? ''}
						</Dialog.Title>
						<Dialog.Description>
							{previewData?.author ?? previewSeed?.author ?? ''}
							{#if previewData}
								· {i18n.locale === 'ja'
									? `${previewData.episode_count}${t.common.episodes}`
									: `${previewData.episode_count} ${t.common.episodes}`}
							{/if}
						</Dialog.Description>
						{#if previewSeed}
							<div class="flex items-center gap-2 pt-1">
								{#if previewSubscribedId}
									<Button size="sm" variant="secondary" href={withBase(`/podcasts/${previewSubscribedId}`)}>
										{t.podcasts.openShowPage}
									</Button>
									<Button
										size="sm"
										variant="ghost"
										onclick={() => previewSeed && void unsubscribeByUrl(previewData?.rss_url ?? previewSeed.rss_url)}
									>
										{t.podcasts.unsubscribe}
									</Button>
								{:else}
									<Button
										size="sm"
										onclick={() => previewSeed && void subscribeUrl(previewData?.rss_url ?? previewSeed.rss_url)}
									>
										<PlusIcon data-icon="inline-start" />
										{t.podcasts.addButton}
									</Button>
								{/if}
							</div>
						{/if}
					</div>
				</div>
			</Dialog.Header>

			{#if previewLoading}
				<div class="flex flex-col gap-3 pt-2">
					<Skeleton class="h-4 w-full" />
					<Skeleton class="h-4 w-5/6" />
					<Skeleton class="h-4 w-3/4" />
					<div class="flex flex-col divide-y divide-border border-y border-border pt-2">
						{#each [0, 1, 2] as row (row)}
							<div class="flex items-center justify-between py-2.5">
								<Skeleton class="h-4 w-2/3" />
								<Skeleton class="h-3 w-12" />
							</div>
						{/each}
					</div>
				</div>
			{:else if previewError}
				<p class="text-sm text-destructive">{previewError}</p>
			{:else if previewData}
				<div class="flex flex-col gap-5 pt-2">
					{#if previewData.description_plain}
						<p class="whitespace-pre-wrap text-sm leading-relaxed text-muted-foreground">
							{previewData.description_plain}
						</p>
					{/if}

					{#if previewData.episodes.length > 0}
						<div class="flex flex-col gap-2">
							<h3 class="text-xs font-medium text-muted-foreground">
								{t.podcasts.previewRecentEpisodes}
							</h3>
							<ul class="divide-y divide-border border-y border-border">
								{#each previewData.episodes as ep, i (i)}
									<li class="flex items-center justify-between gap-4 py-2.5 text-sm">
										<span class="min-w-0 truncate">{ep.title}</span>
										<div class="flex shrink-0 items-center gap-2 text-xs text-muted-foreground">
											{#if ep.published_at}
												<span class="tabular-nums">{formatDate(ep.published_at, i18n.locale)}</span>
											{/if}
											{#if ep.duration_seconds}
												<span class="font-mono tabular-nums">{formatDuration(ep.duration_seconds)}</span>
											{/if}
										</div>
									</li>
								{/each}
							</ul>
						</div>
					{/if}
				</div>
			{/if}
		</Dialog.Content>
	</Dialog.Root>
</div>
