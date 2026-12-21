<script lang="ts">
	import { onMount } from 'svelte';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, authStore, type Podcast, type Tag } from '$lib/api/client.svelte';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import LayoutGridIcon from '@lucide/svelte/icons/layout-grid';
	import ListIcon from '@lucide/svelte/icons/list';
	import XIcon from '@lucide/svelte/icons/x';

	const VIEW_KEY = 'mion-podcasts-view';
	const t = $derived(messages());

	let podcasts = $state<Podcast[]>([]);
	let viewMode = $state<'list' | 'grid'>('list');
	let selectedCategory = $state<string | null>(null);
	let selectedTag = $state<string | null>(null);
	let tagInputs = $state<Record<number, string>>({});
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
			const matchCat = !selectedCategory || (podcast.categories ?? []).includes(selectedCategory);
			const matchTag = !selectedTag || (podcast.tags ?? []).some((tag) => tag.name === selectedTag);
			return matchCat && matchTag;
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
			await load();
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function removeTag(podcastId: number, tagId: number) {
		try {
			await apiRequest(`/api/v1/podcasts/${podcastId}/tags/${tagId}`, { method: 'DELETE' });
			await load();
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
					<span class="mr-1 text-xs text-muted-foreground">{t.podcasts.categories}:</span>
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
					<span class="mr-1 text-xs text-muted-foreground">{t.podcasts.tags}:</span>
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

	{#if loading}
		<p class="text-sm text-muted-foreground">{t.common.loading}</p>
	{:else if filteredPodcasts.length === 0}
		<p class="border-t border-border py-8 text-sm text-muted-foreground">{t.podcasts.empty}</p>
	{:else if viewMode === 'list'}
		<ul class="divide-y divide-border border-y border-border">
			{#each filteredPodcasts as podcast (podcast.id)}
				<li class="flex flex-col gap-3 py-3.5 sm:flex-row sm:items-center sm:justify-between">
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
						<div class="flex min-w-0 flex-col gap-1">
							<div class="flex items-center gap-2">
								<span class="truncate text-sm font-medium">{podcast.title}</span>
								{#if podcast.consecutive_failures > 0}
									<Badge variant="destructive">{t.podcasts.feedError}</Badge>
								{/if}
							</div>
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
						<form class="flex items-center gap-1" onsubmit={(event) => void addTag(podcast.id, event)}>
							<Input
								bind:value={tagInputs[podcast.id]}
								placeholder={t.podcasts.addTagPlaceholder}
								class="h-8 w-28 text-xs"
							/>
						</form>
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
	{:else}
		<div class="grid grid-cols-2 gap-x-5 gap-y-7 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5">
			{#each filteredPodcasts as podcast (podcast.id)}
				<div class="flex flex-col gap-2">
					{#if podcast.image_url}
						<img
							src={podcast.image_url}
							alt=""
							loading="lazy"
							class="aspect-square w-full rounded-md object-cover"
						/>
					{:else}
						<div class="aspect-square w-full rounded-md bg-secondary"></div>
					{/if}
					<div class="flex flex-col gap-0.5">
						<span class="truncate text-sm font-medium">{podcast.title}</span>
						{#if podcast.author}
							<span class="truncate text-xs text-muted-foreground">{podcast.author}</span>
						{/if}
					</div>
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
