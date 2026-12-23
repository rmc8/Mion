<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import * as Tabs from '$lib/components/ui/tabs';
	import * as Select from '$lib/components/ui/select';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import DiscoverPreviewDialog from './components/DiscoverPreviewDialog.svelte';
	import DiscoverChartsTab from './components/DiscoverChartsTab.svelte';
	import DiscoverLocalUpload from './components/DiscoverLocalUpload.svelte';
	import CountryPicker from './components/CountryPicker.svelte';
	import { Input } from '$lib/components/ui/input';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		type Podcast,
		type PodcastPreviewResponse,
		type PodcastSearchResponse,
		type PodcastSearchResult
	} from '$lib/api/client.svelte';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import SearchIcon from '@lucide/svelte/icons/search';

	const t = $derived(messages());

	const PAGE_SIZE = 10;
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
	let lang = $state('ja_jp');

	const selectedLang = $derived(
		LANGS.find((item) => item.code === lang) ?? LANGS[0]
	);

	let activeTab = $state('search');
	const canManageLibrary = $derived(
		authStore.user?.role === 'admin' || authStore.user?.role === 'manager'
	);
	let localPodcasts = $state<Podcast[]>([]);

	function selectCountry(code: string) {
		country = code;
	}

	function handleTabChange(next: string) {
		activeTab = next;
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
				<CountryPicker {country} onSelect={selectCountry} />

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
			<DiscoverChartsTab
				{country}
				onCountryChange={selectCountry}
				{subscribedUrls}
				onSubscribe={(url) => void subscribeUrl(url)}
				onUnsubscribe={(url) => void unsubscribeByUrl(url)}
				onPreview={openPreview}
			/>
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
				<DiscoverLocalUpload {localPodcasts} onUploaded={loadSubscriptions} />
			</Tabs.Content>
		{/if}
	</Tabs.Root>

	<DiscoverPreviewDialog
		bind:open={previewOpen}
		{previewData}
		{previewSeed}
		{previewSubscribedId}
		{previewLoading}
		{previewError}
		onSubscribe={subscribeUrl}
		onUnsubscribe={unsubscribeByUrl}
	/>
</div>
