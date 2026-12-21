<script lang="ts">
	import { onMount } from 'svelte';
	import * as Tabs from '$lib/components/ui/tabs';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		type Podcast,
		type PodcastSearchResponse,
		type PodcastSearchResult
	} from '$lib/api/client.svelte';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import SearchIcon from '@lucide/svelte/icons/search';

	const t = $derived(messages());

	const COUNTRIES = [
		{ code: 'JP', label: 'JP · 日本' },
		{ code: 'US', label: 'US · United States' },
		{ code: 'GB', label: 'GB · United Kingdom' },
		{ code: 'DE', label: 'DE · Deutschland' },
		{ code: 'FR', label: 'FR · France' },
		{ code: 'ES', label: 'ES · España' },
		{ code: 'KR', label: 'KR · 한국' },
		{ code: 'TW', label: 'TW · 台灣' }
	];

	const LANGS = [
		{ code: 'ja_jp', label: '日本語' },
		{ code: 'en_us', label: 'English' }
	];

	const PAGE_SIZE = 10;

	let podcasts = $state<Podcast[]>([]);
	let rssUrl = $state('');
	let searchQuery = $state('');
	let country = $state('JP');
	let lang = $state('ja_jp');
	let searchResults = $state<PodcastSearchResult[]>([]);
	let searchPage = $state(1);
	let hasMore = $state(false);
	let searching = $state(false);
	let hasSearched = $state(false);
	let loading = $state(false);
	let error = $state<string | null>(null);

	const subscribedUrls = $derived(new Set(podcasts.map((p) => p.rss_url)));

	async function load() {
		if (!authStore.token) return;
		loading = true;
		try {
			podcasts = await apiRequest<Podcast[]>('/api/v1/podcasts');
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			loading = false;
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

	async function search(event: SubmitEvent) {
		event.preventDefault();
		await runSearch(1);
	}

	async function subscribeUrl(url: string) {
		error = null;
		try {
			await apiRequest<Podcast>('/api/v1/podcasts', {
				method: 'POST',
				body: JSON.stringify({ rss_url: url })
			});
			rssUrl = '';
			await load();
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function refresh(id: number) {
		error = null;
		try {
			await apiRequest(`/api/v1/podcasts/${id}/refresh`, { method: 'POST' });
			await load();
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function unsubscribe(id: number) {
		try {
			await apiRequest(`/api/v1/subscriptions/${id}`, { method: 'DELETE' });
			podcasts = podcasts.filter((p) => p.id !== id);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	onMount(load);
</script>

<div class="flex flex-col gap-8">
	<div class="flex flex-col gap-1 border-b border-border pb-4">
		<h1 class="text-2xl font-semibold tracking-tight">{t.podcasts.title}</h1>
		<p class="text-sm text-muted-foreground">{t.podcasts.subtitle}</p>
	</div>

	<Tabs.Root value="search" class="flex flex-col gap-4">
		<Tabs.List class="w-fit">
			<Tabs.Trigger value="search">{t.podcasts.tabSearch}</Tabs.Trigger>
			<Tabs.Trigger value="rss">{t.podcasts.tabRss}</Tabs.Trigger>
		</Tabs.List>

		<Tabs.Content value="search" class="flex flex-col gap-4">
			<form class="flex flex-col gap-2 sm:flex-row sm:items-center" onsubmit={search}>
				<Input
					bind:value={searchQuery}
					placeholder={t.podcasts.searchPlaceholder}
					class="sm:max-w-sm"
					required
				/>
				<select
					bind:value={country}
					aria-label={t.podcasts.country}
					class="h-9 rounded-md border border-input bg-background px-2.5 text-sm"
				>
					{#each COUNTRIES as item (item.code)}
						<option value={item.code}>{item.label}</option>
					{/each}
				</select>
				<select
					bind:value={lang}
					aria-label={t.podcasts.language}
					class="h-9 rounded-md border border-input bg-background px-2.5 text-sm"
				>
					{#each LANGS as item (item.code)}
						<option value={item.code}>{item.label}</option>
					{/each}
				</select>
				<Button type="submit" disabled={searching}>
					<SearchIcon data-icon="inline-start" />
					{searching ? t.podcasts.searching : t.podcasts.searchButton}
				</Button>
			</form>

			{#if hasSearched && !searching && searchResults.length === 0}
				<p class="text-sm text-muted-foreground">{t.podcasts.noResults}</p>
			{:else if searchResults.length > 0}
				<ul class="divide-y divide-border border-y border-border">
					{#each searchResults as item (item.rss_url)}
						<li class="flex items-center justify-between gap-4 py-3">
							<div class="flex min-w-0 items-center gap-3">
								{#if item.image_url}
									<img
										src={item.image_url}
										alt=""
										loading="lazy"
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
							</div>
							{#if subscribedUrls.has(item.rss_url)}
								<Badge variant="secondary">{t.podcasts.subscribed}</Badge>
							{:else}
								<Button size="sm" variant="outline" onclick={() => void subscribeUrl(item.rss_url)}>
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

		<Tabs.Content value="rss">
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
		</Tabs.Content>
	</Tabs.Root>

	{#if error}
		<p class="text-sm text-destructive">{error}</p>
	{/if}

	<section class="flex flex-col gap-3">
		<h2 class="text-sm font-medium text-muted-foreground">{t.podcasts.subscribed}</h2>
		{#if loading}
			<p class="text-sm text-muted-foreground">{t.common.loading}</p>
		{:else if podcasts.length === 0}
			<p class="border-t border-border py-8 text-sm text-muted-foreground">{t.podcasts.empty}</p>
		{:else}
			<ul class="divide-y divide-border border-y border-border">
				{#each podcasts as podcast (podcast.id)}
					<li class="flex items-center justify-between gap-4 py-3">
						<div class="flex min-w-0 items-center gap-3">
							{#if podcast.image_url}
								<img
									src={podcast.image_url}
									alt=""
									loading="lazy"
									class="size-12 shrink-0 rounded-md object-cover"
								/>
							{:else}
								<div class="size-12 shrink-0 rounded-md bg-secondary"></div>
							{/if}
							<div class="flex min-w-0 flex-col gap-0.5">
								<div class="flex items-center gap-2">
									<span class="truncate text-sm font-medium">{podcast.title}</span>
									{#if podcast.consecutive_failures > 0}
										<Badge variant="destructive">{t.podcasts.feedError}</Badge>
									{/if}
								</div>
								<span class="truncate text-xs text-muted-foreground">
									{podcast.author ?? podcast.rss_url}
								</span>
							</div>
						</div>

						<div class="flex shrink-0 items-center gap-1">
							<Button size="sm" variant="ghost" onclick={() => void refresh(podcast.id)}>
								<RefreshCwIcon data-icon="inline-start" />
								{t.podcasts.refreshAll}
							</Button>
							<Button size="sm" variant="ghost" onclick={() => void unsubscribe(podcast.id)}>
								{t.podcasts.unsubscribe}
							</Button>
						</div>
					</li>
				{/each}
			</ul>
		{/if}
	</section>
</div>
