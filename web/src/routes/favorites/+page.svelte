<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Badge } from '$lib/components/ui/badge';
	import * as Empty from '$lib/components/ui/empty';
	import CategoryPicker from '$lib/components/CategoryPicker.svelte';
	import {
		apiRequest,
		authStore,
		type Episode,
		type FavoriteCategory,
		type Podcast
	} from '$lib/api/client.svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import { formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';

	const t = $derived(messages());

	let categories = $state.raw<FavoriteCategory[]>([]);
	let podcasts = $state.raw<Podcast[]>([]);
	let episodes = $state.raw<Episode[]>([]);
	let selectedId = $state<number | null>(null);
	let newName = $state('');
	let renameName = $state('');
	let loading = $state(true);
	let busy = $state(false);

	const selectedCategory = $derived(categories.find((category) => category.id === selectedId) ?? null);
	const filteredPodcasts = $derived(
		selectedCategory
			? podcasts.filter((podcast) => selectedCategory.podcast_ids.includes(podcast.id))
			: podcasts
	);
	const filteredEpisodes = $derived(
		selectedCategory
			? episodes.filter((episode) => selectedCategory.episode_ids.includes(episode.id))
			: episodes
	);

	async function loadCategories() {
		categories = await apiRequest<FavoriteCategory[]>('/api/v1/favorite-categories');
		if (selectedId !== null && !categories.some((category) => category.id === selectedId)) {
			selectedId = null;
			renameName = '';
		}
		const current = categories.find((category) => category.id === selectedId);
		if (current) renameName = current.name;
	}

	async function load() {
		if (!authStore.token) {
			loading = false;
			return;
		}
		loading = true;
		try {
			const [cats, allPodcasts, allEpisodes] = await Promise.all([
				apiRequest<FavoriteCategory[]>('/api/v1/favorite-categories'),
				apiRequest<Podcast[]>('/api/v1/podcasts'),
				apiRequest<Episode[]>('/api/v1/episodes?favorite=true&limit=100')
			]);
			categories = cats;
			podcasts = allPodcasts.filter((podcast) => podcast.is_favorited);
			episodes = allEpisodes;
		} catch {
			categories = [];
			podcasts = [];
			episodes = [];
		} finally {
			loading = false;
		}
	}

	function selectCategory(id: number | null) {
		selectedId = id;
		const current = categories.find((category) => category.id === id);
		renameName = current?.name ?? '';
	}

	async function createCategory(event: SubmitEvent) {
		event.preventDefault();
		const name = newName.trim();
		if (!name || busy) return;
		busy = true;
		try {
			await apiRequest('/api/v1/favorite-categories', {
				method: 'POST',
				body: JSON.stringify({ name })
			});
			newName = '';
			await loadCategories();
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			busy = false;
		}
	}

	async function renameCategory() {
		if (selectedId === null || !renameName.trim() || busy) return;
		busy = true;
		try {
			await apiRequest(`/api/v1/favorite-categories/${selectedId}`, {
				method: 'PATCH',
				body: JSON.stringify({ name: renameName.trim() })
			});
			await loadCategories();
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			busy = false;
		}
	}

	async function deleteCategory() {
		if (selectedId === null || busy) return;
		busy = true;
		try {
			await apiRequest(`/api/v1/favorite-categories/${selectedId}`, { method: 'DELETE' });
			selectedId = null;
			renameName = '';
			await loadCategories();
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			busy = false;
		}
	}

	onMount(() => {
		void load();
	});
</script>

<div class="flex flex-col gap-6">
	<header class="flex flex-col gap-1">
		<h1 class="text-2xl font-semibold tracking-tight">{t.podcasts.favorites}</h1>
		<p class="text-sm text-muted-foreground">{t.favorites.subtitle}</p>
	</header>

	{#if loading}
		<p class="text-sm text-muted-foreground">{t.common.loading}</p>
	{:else}
		<div class="flex flex-col gap-3">
			<div class="flex flex-wrap items-center gap-1.5">
				<Button
					size="sm"
					variant={selectedId === null ? 'default' : 'outline'}
					onclick={() => selectCategory(null)}
				>
					{t.podcasts.all}
				</Button>
				{#each categories as category (category.id)}
					<Button
						size="sm"
						variant={selectedId === category.id ? 'default' : 'outline'}
						onclick={() => selectCategory(category.id)}
					>
						{category.name}
						<Badge variant="secondary" class="ms-1 font-mono tabular-nums">
							{category.item_count}
						</Badge>
					</Button>
				{/each}
			</div>

			<form class="flex flex-wrap items-center gap-2" onsubmit={createCategory}>
				<Input
					class="w-full sm:w-56"
					placeholder={t.favorites.newCategoryPlaceholder}
					bind:value={newName}
				/>
				<Button type="submit" size="sm" variant="outline" disabled={busy || !newName.trim()}>
					{t.common.add}
				</Button>
			</form>

			{#if selectedCategory}
				<div class="flex flex-wrap items-center gap-2">
					<Input class="w-full sm:w-56" bind:value={renameName} />
					<Button
						size="sm"
						variant="outline"
						disabled={busy || !renameName.trim()}
						onclick={() => void renameCategory()}
					>
						{t.common.save}
					</Button>
					<Button size="sm" variant="ghost" disabled={busy} onclick={() => void deleteCategory()}>
						<Trash2Icon data-icon="inline-start" />
						{t.common.delete}
					</Button>
				</div>
			{/if}
		</div>

		{#if filteredPodcasts.length === 0 && filteredEpisodes.length === 0}
			<Empty.Root class="p-4">
				<Empty.Header>
					<Empty.Title>
						{selectedCategory ? t.favorites.emptyCategory : t.favorites.empty}
					</Empty.Title>
				</Empty.Header>
			</Empty.Root>
		{:else}
			{#if filteredPodcasts.length > 0}
				<section class="flex flex-col gap-3">
					<h2 class="text-sm font-medium">{t.search.podcasts}</h2>
					<div class="flex flex-col divide-y divide-border border-y border-border">
						{#each filteredPodcasts as podcast (podcast.id)}
							<div class="flex items-center justify-between gap-4 py-3">
								<div class="flex min-w-0 items-center gap-3">
									<a href={withBase(`/podcasts/${podcast.id}`)} class="shrink-0 hover:opacity-85">
										{#if podcast.image_url}
											<img
												src={podcast.image_url}
												alt=""
												loading="lazy"
												decoding="async"
												class="size-12 rounded-md object-cover"
											/>
										{:else}
											<div class="size-12 rounded-md bg-secondary"></div>
										{/if}
									</a>
									<div class="flex min-w-0 flex-col gap-0.5">
										<a
											href={withBase(`/podcasts/${podcast.id}`)}
											class="truncate text-sm font-medium hover:underline"
										>
											{podcast.title}
										</a>
										{#if podcast.author}
											<span class="truncate text-xs text-muted-foreground">{podcast.author}</span>
										{/if}
									</div>
								</div>
								<CategoryPicker
									itemType="podcast"
									itemId={podcast.id}
									{categories}
									onChanged={loadCategories}
								/>
							</div>
						{/each}
					</div>
				</section>
			{/if}

			{#if filteredEpisodes.length > 0}
				<section class="flex flex-col gap-3">
					<h2 class="text-sm font-medium">{t.search.episodes}</h2>
					<div class="flex flex-col divide-y divide-border border-y border-border">
						{#each filteredEpisodes as episode (episode.id)}
							<div class="flex items-center justify-between gap-4 py-3">
								<div class="flex min-w-0 items-center gap-3">
									<a href={withBase(`/episodes/${episode.id}`)} class="shrink-0 hover:opacity-85">
										{#if episode.image_url}
											<img
												src={episode.image_url}
												alt=""
												loading="lazy"
												decoding="async"
												class="size-12 rounded-md object-cover"
											/>
										{:else}
											<div class="size-12 rounded-md bg-secondary"></div>
										{/if}
									</a>
									<div class="flex min-w-0 flex-col gap-0.5">
										<a
											href={withBase(`/episodes/${episode.id}`)}
											class="truncate text-sm font-medium hover:underline"
										>
											{episode.title}
										</a>
										<div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
											{#if episode.podcast_title}
												<span class="truncate">{episode.podcast_title}</span>
											{/if}
											{#if episode.duration_seconds}
												<span class="font-mono tabular-nums">
													{formatDuration(episode.duration_seconds)}
												</span>
											{/if}
										</div>
									</div>
								</div>
								<CategoryPicker
									itemType="episode"
									itemId={episode.id}
									{categories}
									onChanged={loadCategories}
								/>
							</div>
						{/each}
					</div>
				</section>
			{/if}
		{/if}
	{/if}
</div>
