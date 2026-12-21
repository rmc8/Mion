<script lang="ts">
	import { onMount } from 'svelte';
	import * as Tabs from '$lib/components/ui/tabs';
	import * as Popover from '$lib/components/ui/popover';
	import * as Command from '$lib/components/ui/command';
	import * as Select from '$lib/components/ui/select';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import { getCountryOptions } from '$lib/utils/countries';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		type Podcast,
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

	let subscribedUrls = $state<Set<string>>(new Set());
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

	function selectCountry(code: string) {
		country = code;
		countryOpen = false;
	}
	let searchResults = $state<PodcastSearchResult[]>([]);
	let searchPage = $state(1);
	let hasMore = $state(false);
	let searching = $state(false);
	let hasSearched = $state(false);
	let error = $state<string | null>(null);

	async function loadSubscriptions() {
		if (!authStore.token) return;
		try {
			const pods = await apiRequest<Podcast[]>('/api/v1/podcasts');
			subscribedUrls = new Set(pods.map((p) => p.rss_url));
		} catch {
			// keep empty set on error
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

	onMount(loadSubscriptions);
</script>

<div class="flex flex-col gap-8">
	<div class="flex flex-col gap-1 border-b border-border pb-4">
		<h1 class="text-2xl font-semibold tracking-tight">{t.podcasts.discoverTitle}</h1>
		<p class="text-sm text-muted-foreground">{t.podcasts.discoverSubtitle}</p>
	</div>

	<Tabs.Root value="search" class="flex flex-col gap-4">
		<Tabs.List class="w-fit">
			<Tabs.Trigger value="search">{t.podcasts.tabSearch}</Tabs.Trigger>
			<Tabs.Trigger value="rss">{t.podcasts.tabRss}</Tabs.Trigger>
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
			{#if error}
				<p class="text-sm text-destructive">{error}</p>
			{/if}
		</Tabs.Content>
	</Tabs.Root>
</div>
