<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import * as Card from '$lib/components/ui/card';
	import * as Empty from '$lib/components/ui/empty';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { Spinner } from '$lib/components/ui/spinner';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, authStore, type Podcast, type Tag } from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import { cn } from '$lib/utils';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';
	import ListIcon from '@lucide/svelte/icons/list';
	import XIcon from '@lucide/svelte/icons/x';
	import HeartIcon from '@lucide/svelte/icons/heart';

	interface HttpsUpgrade {
		podcast_id: number;
		title: string;
		http_url: string;
		https_url: string;
	}

	const VIEW_KEY = 'mion-podcasts-view';
	const t = $derived(messages());

	let podcasts = $state.raw<Podcast[]>([]);
	let httpsUpgrades = $state.raw<HttpsUpgrade[]>([]);
	let upgradingUrls = $state(false);
	let viewMode = $state<'list' | 'grid'>('list');
	let selectedCategory = $state<string | null>(null);
	let selectedTag = $state<string | null>(null);
	let favoritesOnly = $state(false);
	let tagInputs = $state<Record<number, string>>({});
	let refreshingIds = $state<Record<number, boolean>>({});
	let loading = $state(false);
	let error = $state<string | null>(null);

	const allCategories = $derived(
		[...new Set(podcasts.flatMap((p) => p.categories ?? []))].sort((a, b) => a.localeCompare(b))
	);
	const allTags = $derived(
		[...new Set(podcasts.flatMap((p) => (p.tags ?? []).map((tag) => tag.name)))].sort((a, b) =>
			a.localeCompare(b)
		)
	);
	const filteredPodcasts = $derived(
		podcasts.filter((podcast) => {
			const matchFav = !favoritesOnly || Boolean(podcast.is_favorited);
			const matchCat = !selectedCategory || (podcast.categories ?? []).includes(selectedCategory);
			const matchTag = !selectedTag || (podcast.tags ?? []).some((tag) => tag.name === selectedTag);
			return matchFav && matchCat && matchTag;
		})
	);

	function setView(mode: 'list' | 'grid') {
		viewMode = mode;
		try {
			localStorage.setItem(VIEW_KEY, mode);
		} catch {
			// ignore storage errors
		}
	}

	async function load(silent = false) {
		if (!authStore.token) return;
		if (!silent) loading = true;
		try {
			podcasts = await apiRequest<Podcast[]>('/api/v1/podcasts');
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			if (!silent) loading = false;
		}
	}

	async function loadHttpsUpgrades() {
		try {
			const res = await apiRequest<{ upgrades: HttpsUpgrade[] }>('/api/v1/podcasts/https-upgrades');
			httpsUpgrades = res.upgrades ?? [];
		} catch {
			httpsUpgrades = [];
		}
	}

	async function upgradeHttpFeeds() {
		if (upgradingUrls || httpsUpgrades.length === 0) return;
		upgradingUrls = true;
		try {
			for (const upgrade of httpsUpgrades) {
				await apiRequest(`/api/v1/podcasts/${upgrade.podcast_id}/upgrade-url`, { method: 'POST' });
			}
			toast(t.podcasts.httpsUpgraded);
			await load(true);
			await loadHttpsUpgrades();
		} catch (err) {
			toast.error(
				err instanceof ApiClientError ? translateError(err.code) : t.podcasts.httpsUpgradeFailed
			);
		} finally {
			upgradingUrls = false;
		}
	}

	async function refresh(id: number) {
		refreshingIds[id] = true;
		error = null;
		try {
			await apiRequest(`/api/v1/podcasts/${id}/refresh`, { method: 'POST' });
			await load(true);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			refreshingIds[id] = false;
		}
	}

	async function toggleFavorite(podcast: Podcast) {
		const next = !podcast.is_favorited;
		try {
			await apiRequest(`/api/v1/podcasts/${podcast.id}/favorite`, {
				method: next ? 'POST' : 'DELETE'
			});
			podcasts = podcasts.map((p) => (p.id === podcast.id ? { ...p, is_favorited: next } : p));
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function unsubscribe(id: number) {
		const target = podcasts.find((p) => p.id === id);
		try {
			await apiRequest(`/api/v1/subscriptions/${id}`, { method: 'DELETE' });
			podcasts = podcasts.filter((p) => p.id !== id);
			if (target) {
				toast(target.title, {
					description: t.podcasts.unsubscribed,
					action: {
						label: t.podcasts.undo,
						onClick: () => {
							void apiRequest('/api/v1/podcasts', {
								method: 'POST',
								body: JSON.stringify({ rss_url: target.rss_url })
							}).then(() => load(true));
						}
					}
				});
			}
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function addTag(podcastId: number, event: SubmitEvent) {
		event.preventDefault();
		const name = (tagInputs[podcastId] ?? '').trim();
		if (!name) return;
		try {
			await apiRequest<Tag>(`/api/v1/podcasts/${podcastId}/tags`, {
				method: 'POST',
				body: JSON.stringify({ name })
			});
			tagInputs[podcastId] = '';
			await load(true);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function removeTag(podcastId: number, tagId: number) {
		try {
			await apiRequest(`/api/v1/podcasts/${podcastId}/tags/${tagId}`, { method: 'DELETE' });
			await load(true);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	onMount(() => {
		try {
			const saved = localStorage.getItem(VIEW_KEY);
			if (saved === 'list' || saved === 'grid') viewMode = saved;
		} catch {
			// ignore
		}
		void load();
		void loadHttpsUpgrades();
	});
</script>

<div class="flex flex-col gap-6">
	<div class="flex flex-wrap items-end justify-between gap-4 border-b border-border pb-4">
		<div class="flex flex-col gap-1">
			<h1 class="text-2xl font-semibold tracking-tight">{t.podcasts.title}</h1>
			<p class="text-sm text-muted-foreground">{t.podcasts.subtitle}</p>
		</div>

		<div class="flex items-center gap-1">
			<Button
				size="sm"
				variant={favoritesOnly ? 'secondary' : 'ghost'}
				onclick={() => (favoritesOnly = !favoritesOnly)}
			>
				<HeartIcon data-icon="inline-start" class={favoritesOnly ? 'fill-current' : ''} />
				{t.podcasts.favorites}
			</Button>
			<Button
				size="icon-sm"
				variant={viewMode === 'list' ? 'secondary' : 'ghost'}
				onclick={() => setView('list')}
				aria-label={t.podcasts.viewList}
			>
				<ListIcon />
			</Button>
			<Button
				size="icon-sm"
				variant={viewMode === 'grid' ? 'secondary' : 'ghost'}
				onclick={() => setView('grid')}
				aria-label={t.podcasts.viewGrid}
			>
				<LayoutGridIcon />
			</Button>
		</div>
	</div>

	{#if allCategories.length > 0 || allTags.length > 0}
		<div class="flex flex-col gap-2">
			{#if allCategories.length > 0}
				<div class="flex flex-wrap items-center gap-1.5">
					<span class="me-1 text-xs text-muted-foreground">{t.podcasts.categories}:</span>
					<Button
						size="sm"
						variant={selectedCategory === null ? 'secondary' : 'ghost'}
						onclick={() => (selectedCategory = null)}
					>
						{t.podcasts.all}
					</Button>
					{#each allCategories as category (category)}
						<Button
							size="sm"
							variant={selectedCategory === category ? 'secondary' : 'ghost'}
							onclick={() => (selectedCategory = selectedCategory === category ? null : category)}
						>
							{category}
						</Button>
					{/each}
				</div>
			{/if}

			{#if allTags.length > 0}
				<div class="flex flex-wrap items-center gap-1.5">
					<span class="me-1 text-xs text-muted-foreground">{t.podcasts.tags}:</span>
					<Button
						size="sm"
						variant={selectedTag === null ? 'secondary' : 'ghost'}
						onclick={() => (selectedTag = null)}
					>
						{t.podcasts.all}
					</Button>
					{#each allTags as tag (tag)}
						<Button
							size="sm"
							variant={selectedTag === tag ? 'default' : 'outline'}
							onclick={() => (selectedTag = selectedTag === tag ? null : tag)}
						>
							#{tag}
						</Button>
					{/each}
				</div>
			{/if}
		</div>
	{/if}

	{#if error}
		<p class="text-sm text-destructive">{error}</p>
	{/if}

	{#if httpsUpgrades.length > 0}
		<Card.Root>
			<Card.Content class="flex flex-col gap-3 p-4 sm:flex-row sm:items-center sm:justify-between">
				<div class="flex min-w-0 flex-col gap-0.5">
					<span class="text-sm font-medium">{t.podcasts.httpsUpgradeTitle}</span>
					<span class="truncate text-xs text-muted-foreground">
						{t.podcasts.httpsUpgradeDescription}
						{httpsUpgrades.map((item) => item.title).join(', ')}
					</span>
				</div>
				<Button size="sm" variant="outline" disabled={upgradingUrls} onclick={() => void upgradeHttpFeeds()}>
					{t.podcasts.httpsUpgrade}
				</Button>
			</Card.Content>
		</Card.Root>
	{/if}

	{#if loading}
		<div class="flex flex-col divide-y divide-border border-y border-border">
			{#each [0, 1, 2, 3] as row (row)}
				<div class="flex items-center gap-3 py-3.5">
					<Skeleton class="size-12 rounded-md" />
					<div class="flex flex-1 flex-col gap-2">
						<Skeleton class="h-4 w-48" />
						<Skeleton class="h-3 w-28" />
					</div>
				</div>
			{/each}
		</div>
	{:else if filteredPodcasts.length === 0}
		<Empty.Root class="border-0 p-4">
			<Empty.Header>
				<Empty.Title>{t.podcasts.empty}</Empty.Title>
			</Empty.Header>
			<Empty.Content class="flex-row justify-center gap-2">
				<Button href={withBase('/discover')} size="sm" variant="outline">{t.nav.discover}</Button>
				<Button href={withBase('/settings?section=storage')} size="sm" variant="ghost">
					{t.settings.opmlImport}
				</Button>
			</Empty.Content>
		</Empty.Root>
	{:else if viewMode === 'list'}
		<ul class="divide-y divide-border border-y border-border">
			{#each filteredPodcasts as podcast (podcast.id)}
				<li class="flex flex-col gap-3 py-3.5 sm:flex-row sm:items-center sm:justify-between">
					<div class="flex min-w-0 items-center gap-3">
						<a href={withBase(`/podcasts/${podcast.id}`)} class="flex min-w-0 items-center gap-3 hover:opacity-85">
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
						</a>
						<div class="flex min-w-0 flex-col gap-1">
							<a href={withBase(`/podcasts/${podcast.id}`)} class="flex items-center gap-2 hover:opacity-85">
								<span class="truncate text-sm font-medium">{podcast.title}</span>
								{#if podcast.is_shared}
									<Badge variant="secondary">{t.podcasts.shared}</Badge>
								{/if}
								{#if podcast.consecutive_failures > 0}
									<Badge variant="destructive">{t.podcasts.feedError}</Badge>
								{/if}
							</a>
							<div class="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
								{#if podcast.author}
									<span class="truncate">{podcast.author}</span>
								{/if}
								{#each podcast.tags ?? [] as tag (tag.id)}
									<button
										type="button"
										onclick={() => void removeTag(podcast.id, tag.id)}
										class="inline-flex items-center gap-0.5 rounded bg-secondary px-1.5 py-0.5 text-xs text-secondary-foreground hover:opacity-80"
										aria-label={`Remove tag ${tag.name}`}
									>
										#{tag.name}
										<XIcon class="size-3" />
									</button>
								{/each}
							</div>
						</div>
					</div>

					<div class="flex shrink-0 items-center gap-1.5">
						<Button
							size="icon-sm"
							variant="ghost"
							onclick={() => void toggleFavorite(podcast)}
							aria-label={podcast.is_favorited ? t.podcasts.unfavorite : t.podcasts.favorite}
							aria-pressed={Boolean(podcast.is_favorited)}
						>
							<HeartIcon class={podcast.is_favorited ? 'fill-current text-foreground' : 'text-muted-foreground'} />
						</Button>
						<form class="flex items-center gap-1" onsubmit={(event) => void addTag(podcast.id, event)}>
							<Input
								bind:value={tagInputs[podcast.id]}
								placeholder={t.podcasts.addTagPlaceholder}
								class="h-8 w-28 text-xs"
							/>
						</form>
						<Button
							size="sm"
							variant="ghost"
							disabled={Boolean(refreshingIds[podcast.id])}
							onclick={() => void refresh(podcast.id)}
						>
							{#if refreshingIds[podcast.id]}
								<Spinner data-icon="inline-start" />
							{:else}
								<RefreshCwIcon data-icon="inline-start" />
							{/if}
							{t.podcasts.refreshAll}
						</Button>
						{#if podcast.subscribed !== false}
							<Button size="sm" variant="ghost" onclick={() => void unsubscribe(podcast.id)}>
								{t.podcasts.unsubscribe}
							</Button>
						{/if}
					</div>
				</li>
			{/each}
		</ul>
	{:else}
		<div class="grid grid-cols-2 gap-x-5 gap-y-7 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5">
			{#each filteredPodcasts as podcast (podcast.id)}
				<div class="flex flex-col gap-2">
					<a href={withBase(`/podcasts/${podcast.id}`)} class="flex flex-col gap-2 hover:opacity-85">
						<div class="relative">
							{#if podcast.image_url}
								<img
									src={podcast.image_url}
									alt=""
									loading="lazy"
									decoding="async"
									class="aspect-square w-full rounded-md object-cover"
								/>
							{:else}
								<div class="aspect-square w-full rounded-md bg-secondary"></div>
							{/if}
							{#if podcast.has_unplayed}
								<span
									class="absolute end-2 top-2 size-2.5 rounded-full bg-primary ring-2 ring-background"
									title={t.podcasts.hasUnplayed}
									aria-label={t.podcasts.hasUnplayed}
								></span>
							{/if}
						</div>
						<div class="flex items-start justify-between gap-2">
							<div class="flex min-w-0 flex-col gap-0.5">
								<span class="truncate text-sm font-medium">{podcast.title}</span>
								{#if podcast.author}
									<span class="truncate text-xs text-muted-foreground">{podcast.author}</span>
								{/if}
								{#if podcast.is_shared}
									<Badge variant="secondary" class="w-fit">{t.podcasts.shared}</Badge>
								{/if}
							</div>
							<button
								type="button"
								onclick={(event) => {
									event.preventDefault();
									event.stopPropagation();
									void toggleFavorite(podcast);
								}}
								aria-label={podcast.is_favorited ? t.podcasts.unfavorite : t.podcasts.favorite}
								aria-pressed={Boolean(podcast.is_favorited)}
								class="shrink-0 p-0.5 text-muted-foreground hover:text-foreground"
							>
								<HeartIcon class={cn('size-4', podcast.is_favorited && 'fill-current text-foreground')} />
							</button>
						</div>
					</a>
					{#if (podcast.tags ?? []).length > 0}
						<div class="flex flex-wrap gap-1">
							{#each podcast.tags as tag (tag.id)}
								<span class="rounded bg-secondary px-1.5 py-0.5 text-xs text-secondary-foreground">
									#{tag.name}
								</span>
							{/each}
						</div>
					{/if}
				</div>
			{/each}
		</div>
	{/if}
</div>
