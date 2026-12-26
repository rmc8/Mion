<script lang="ts">
	import { untrack } from 'svelte';
	import { toast } from 'svelte-sonner';
	import * as Select from '$lib/components/ui/select';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		apiRequestWithTotal,
		type Episode
	} from '$lib/api/client.svelte';
	import {
		canUseOfflineStorage,
		downloadEpisodeOffline,
		isEpisodeOffline,
		removeOfflineEpisode
	} from '$lib/offline/downloads.svelte';
	import SearchIcon from '@lucide/svelte/icons/search';
	import XIcon from '@lucide/svelte/icons/x';
	import ChevronLeftIcon from '@lucide/svelte/icons/chevron-left';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import HeartIcon from '@lucide/svelte/icons/heart';
	import PodcastEpisodeRow from './PodcastEpisodeRow.svelte';

	let {
		podcastId,
		refreshKey,
		onError,
		onTotalChange
	}: {
		podcastId: number;
		refreshKey: number;
		onError: (message: string) => void;
		onTotalChange: (total: number) => void;
	} = $props();

	const PAGE_SIZE = 20;
	const t = $derived(messages());

	let episodes = $state.raw<Episode[]>([]);
	let searchInput = $state('');
	let appliedQuery = $state('');
	let sortOrder = $state<'newest' | 'oldest' | 'longest' | 'shortest' | 'title'>('newest');
	let statusFilter = $state<'all' | 'unplayed' | 'in_progress' | 'completed'>('all');
	let favoritesOnly = $state(false);
	let currentPage = $state(1);
	let episodesLoading = $state(false);
	let episodesTopEl = $state<HTMLDivElement | null>(null);
	let selectedEpisodeIds = $state<Set<number>>(new Set());
	let bulkBusy = $state(false);
	let filteredTotal = $state(0);

	const allOnPageSelected = $derived(
		episodes.length > 0 && episodes.every((episode) => selectedEpisodeIds.has(episode.id))
	);
	const totalPages = $derived(Math.max(1, Math.ceil(filteredTotal / PAGE_SIZE)));
	const rangeStart = $derived(filteredTotal === 0 ? 0 : (currentPage - 1) * PAGE_SIZE + 1);
	const rangeEnd = $derived(Math.min(filteredTotal, currentPage * PAGE_SIZE));
	const sortOptions = $derived([
		{ value: 'newest', label: t.podcasts.sortNewest },
		{ value: 'oldest', label: t.podcasts.sortOldest },
		{ value: 'longest', label: t.podcasts.sortLongest },
		{ value: 'shortest', label: t.podcasts.sortShortest },
		{ value: 'title', label: t.podcasts.sortTitle }
	]);
	const sortLabel = $derived(sortOptions.find((o) => o.value === sortOrder)?.label ?? t.podcasts.sortNewest);
	const statusOptions = $derived([
		{ value: 'all', label: t.episode.statusAll },
		{ value: 'unplayed', label: t.episode.statusUnplayed },
		{ value: 'in_progress', label: t.episode.statusInProgress },
		{ value: 'completed', label: t.episode.statusCompleted }
	]);
	const statusLabel = $derived(statusOptions.find((o) => o.value === statusFilter)?.label ?? t.episode.statusAll);

	async function fetchEpisodes(silent = false) {
		if (!Number.isFinite(podcastId)) return;
		if (!silent) episodesLoading = true;
		try {
			const params = new URLSearchParams({
				podcast_id: String(podcastId),
				limit: String(PAGE_SIZE),
				offset: String((currentPage - 1) * PAGE_SIZE),
				sort: sortOrder
			});
			if (appliedQuery) {
				params.set('q', appliedQuery);
			}
			if (favoritesOnly) {
				params.set('favorite', 'true');
			}
			if (statusFilter !== 'all') {
				params.set('status', statusFilter);
			}
			const result = await apiRequestWithTotal<Episode[]>(`/api/v1/episodes?${params.toString()}`);
			episodes = result.data;
			const visibleIds = new Set(episodes.map((episode) => episode.id));
			selectedEpisodeIds = new Set([...selectedEpisodeIds].filter((id) => visibleIds.has(id)));
			filteredTotal = result.total;
			if (!appliedQuery && !favoritesOnly && statusFilter === 'all') {
				onTotalChange(result.total);
			}
		} catch (err) {
			onError(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			if (!silent) episodesLoading = false;
		}
	}

	function handleSearchSubmit(event: SubmitEvent) {
		event.preventDefault();
		appliedQuery = searchInput.trim();
		currentPage = 1;
		void fetchEpisodes();
	}

	function clearSearch() {
		searchInput = '';
		appliedQuery = '';
		currentPage = 1;
		void fetchEpisodes();
	}

	function handleSortChange() {
		currentPage = 1;
		void fetchEpisodes();
	}

	function toggleFavoritesFilter() {
		favoritesOnly = !favoritesOnly;
		currentPage = 1;
		void fetchEpisodes();
	}

	function toggleEpisodeSelected(id: number) {
		const next = new Set(selectedEpisodeIds);
		if (next.has(id)) next.delete(id);
		else next.add(id);
		selectedEpisodeIds = next;
	}

	function toggleAllOnPage() {
		selectedEpisodeIds = allOnPageSelected ? new Set() : new Set(episodes.map((episode) => episode.id));
	}

	function clearSelection() {
		selectedEpisodeIds = new Set();
	}

	async function runBulk(action: string) {
		if (selectedEpisodeIds.size === 0 || bulkBusy) return;
		bulkBusy = true;
		try {
			await apiRequest('/api/v1/library/bulk', {
				method: 'POST',
				body: JSON.stringify({ action, episode_ids: [...selectedEpisodeIds] })
			});
			toast(t.episode.bulkDone);
			selectedEpisodeIds = new Set();
			await fetchEpisodes(true);
		} catch (err) {
			onError(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			bulkBusy = false;
		}
	}

	async function toggleEpisodeFavorite(episode: Episode) {
		const next = !episode.is_favorited;
		try {
			await apiRequest(`/api/v1/episodes/${episode.id}/favorite`, {
				method: next ? 'POST' : 'DELETE'
			});
			if (!next && favoritesOnly) {
				await fetchEpisodes();
			} else {
				episodes = episodes.map((e) => (e.id === episode.id ? { ...e, is_favorited: next } : e));
			}
		} catch (err) {
			onError(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	function goToPage(next: number, scrollToTop = false) {
		const clamped = Math.max(1, Math.min(totalPages, next));
		if (clamped === currentPage) return;
		currentPage = clamped;
		if (scrollToTop) {
			episodesTopEl?.scrollIntoView({ behavior: 'smooth', block: 'start' });
		}
		void fetchEpisodes();
	}

	async function enqueue(episodeId: number, mode: 'play_next' | 'append') {
		await apiRequest('/api/v1/queue', {
			method: 'POST',
			body: JSON.stringify({ episode_id: episodeId, mode })
		});
	}

	async function toggleOffline(episode: Episode) {
		if (!canUseOfflineStorage()) {
			toast.error(t.episode.offlineRequiresHttps);
			return;
		}
		if (isEpisodeOffline(episode.id)) {
			await removeOfflineEpisode(episode.id);
			toast(t.episode.offlineRemovedToast);
			return;
		}
		const ok = await downloadEpisodeOffline(episode);
		if (ok) {
			toast(t.episode.offlineSavedToast);
		} else {
			toast.error(t.episode.offlineFailedToast);
		}
	}

	async function toggleCompleted(episode: Episode) {
		const nextCompleted = !episode.completed;
		const now = Date.now();
		const targetPosition = nextCompleted ? (episode.duration_seconds ?? episode.position_seconds ?? 0) : 0;
		try {
			await apiRequest('/api/v1/progress', {
				method: 'POST',
				body: JSON.stringify({
					sent_at: now,
					client: 'web',
					updates: [
						{
							episode_id: episode.id,
							position: targetPosition,
							at: now,
							listened: 0,
							duration: episode.duration_seconds ?? null,
							finished: nextCompleted
						}
					]
				})
			});
			await fetchEpisodes(true);
		} catch (err) {
			onError(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	async function downloadEpisode(episodeId: number) {
		try {
			await apiRequest(`/api/v1/episodes/${episodeId}/download`, { method: 'POST' });
		} catch (err) {
			onError(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	let lastRefreshKey = 0;
	$effect(() => {
		const key = refreshKey;
		if (key !== lastRefreshKey) {
			lastRefreshKey = key;
			untrack(() => void fetchEpisodes(key > 0));
		}
	});

	$effect(() => {
		const id = podcastId;
		untrack(() => {
			void id;
			void fetchEpisodes();
		});
	});
</script>

{#snippet pager(scrollToTop: boolean)}
	<div class="flex flex-wrap items-center justify-center gap-3 text-xs text-muted-foreground">
		{#if totalPages > 1}
			<Button
				size="sm"
				variant="outline"
				disabled={currentPage <= 1 || episodesLoading}
				onclick={() => goToPage(currentPage - 1, scrollToTop)}
			>
				<ChevronLeftIcon class="cn-rtl-flip" data-icon="inline-start" />
				{t.podcasts.prevPage}
			</Button>
			<span class="px-1 font-mono tabular-nums">{currentPage} / {totalPages}</span>
			<Button
				size="sm"
				variant="outline"
				disabled={currentPage >= totalPages || episodesLoading}
				onclick={() => goToPage(currentPage + 1, scrollToTop)}
			>
				{t.podcasts.nextPage}
				<ChevronRightIcon class="cn-rtl-flip" data-icon="inline-end" />
			</Button>
		{/if}
		<span class="font-mono tabular-nums">
			{rangeStart}–{rangeEnd} / {i18n.locale === 'ja' ? `${filteredTotal}${t.common.episodes}` : `${filteredTotal} ${t.common.episodes}`}
		</span>
	</div>
{/snippet}

<div class="flex flex-col gap-4">
	<div bind:this={episodesTopEl} class="flex flex-col gap-2 scroll-mt-4 sm:flex-row sm:items-center sm:justify-between">
		<form class="flex min-w-0 flex-1 items-center gap-2 sm:max-w-sm" onsubmit={handleSearchSubmit}>
			<div class="relative flex-1">
				<SearchIcon class="pointer-events-none absolute top-1/2 start-2.5 size-4 -translate-y-1/2 text-muted-foreground" />
				<Input
					type="search"
					placeholder={t.podcasts.searchEpisodesPlaceholder}
					class="ps-8 pe-8"
					bind:value={searchInput}
				/>
				{#if searchInput || appliedQuery}
					<button
						type="button"
						onclick={clearSearch}
						class="absolute top-1/2 end-2 -translate-y-1/2 text-muted-foreground hover:text-foreground"
						aria-label={t.podcasts.clearSearch}
					>
						<XIcon class="size-4" />
					</button>
				{/if}
			</div>
			<Button type="submit" variant="outline">{t.podcasts.searchButton}</Button>
		</form>

		<div class="flex flex-wrap items-center gap-2">
			<Button
				variant={favoritesOnly ? 'secondary' : 'outline'}
				onclick={toggleFavoritesFilter}
				aria-pressed={favoritesOnly}
			>
				<HeartIcon data-icon="inline-start" class={favoritesOnly ? 'fill-current' : ''} />
				{t.podcasts.favorites}
			</Button>
			<Select.Root
				type="single"
				value={statusFilter}
				onValueChange={(value) => {
					statusFilter = value as typeof statusFilter;
					currentPage = 1;
					void fetchEpisodes();
				}}
			>
				<Select.Trigger class="w-28" aria-label={t.podcasts.filterStatus}>
					{statusLabel}
				</Select.Trigger>
				<Select.Content>
					<Select.Group>
						{#each statusOptions as opt (opt.value)}
							<Select.Item value={opt.value} label={opt.label} />
						{/each}
					</Select.Group>
				</Select.Content>
			</Select.Root>
			<Select.Root
				type="single"
				value={sortOrder}
				onValueChange={(value) => {
					sortOrder = value as typeof sortOrder;
					handleSortChange();
				}}
			>
				<Select.Trigger class="w-36" aria-label={t.podcasts.sortEpisodes}>
					{sortLabel}
				</Select.Trigger>
				<Select.Content>
					<Select.Group>
						{#each sortOptions as opt (opt.value)}
							<Select.Item value={opt.value} label={opt.label} />
						{/each}
					</Select.Group>
				</Select.Content>
			</Select.Root>
		</div>
	</div>

	{#if !episodesLoading && episodes.length > 0 && totalPages > 1}
		{@render pager(false)}
	{/if}

	{#if episodes.length > 0}
		<div class="flex flex-wrap items-center gap-2 text-xs">
			<label class="flex items-center gap-1.5 text-muted-foreground">
				<input
					type="checkbox"
					class="size-4 accent-primary"
					checked={allOnPageSelected}
					onchange={toggleAllOnPage}
					aria-label={t.episode.selectAll}
				/>
				{t.episode.selectAll}
			</label>
			{#if selectedEpisodeIds.size > 0}
				<span class="text-muted-foreground">
					{selectedEpisodeIds.size} {t.episode.bulkSelected}
				</span>
				<Button size="xs" variant="outline" disabled={bulkBusy} onclick={() => void runBulk('mark_played')}>
					{t.episode.bulkMarkPlayed}
				</Button>
				<Button size="xs" variant="outline" disabled={bulkBusy} onclick={() => void runBulk('mark_unplayed')}>
					{t.episode.bulkMarkUnplayed}
				</Button>
				<Button size="xs" variant="outline" disabled={bulkBusy} onclick={() => void runBulk('queue_append')}>
					{t.episode.bulkQueue}
				</Button>
				<Button size="xs" variant="outline" disabled={bulkBusy} onclick={() => void runBulk('delete_downloads')}>
					{t.episode.bulkDeleteDownloads}
				</Button>
				<Button size="xs" variant="ghost" disabled={bulkBusy} onclick={clearSelection}>
					{t.episode.clearSelection}
				</Button>
			{/if}
		</div>
	{/if}

	{#if episodesLoading}
		<div class="flex flex-col divide-y divide-border border-y border-border">
			{#each [0, 1, 2, 3, 4] as row (row)}
				<div class="flex items-center gap-3 py-3.5">
					<Skeleton class="h-4 w-3/5" />
					<Skeleton class="ms-auto h-4 w-16" />
				</div>
			{/each}
		</div>
	{:else if episodes.length === 0}
		<p class="border-t border-border py-8 text-sm text-muted-foreground">
			{appliedQuery ? t.podcasts.noMatchingEpisodes : t.home.noEpisodes}
		</p>
	{:else}
		<ul class="divide-y divide-border border-y border-border">
			{#each episodes as episode (episode.id)}
				<PodcastEpisodeRow
					{episode}
					selected={selectedEpisodeIds.has(episode.id)}
					onToggleSelected={() => toggleEpisodeSelected(episode.id)}
					onEnqueue={enqueue}
					onToggleFavorite={toggleEpisodeFavorite}
					onToggleCompleted={toggleCompleted}
					onToggleOffline={toggleOffline}
					onDownload={downloadEpisode}
				/>
			{/each}
		</ul>

		<div class="pt-1">
			{@render pager(true)}
		</div>
	{/if}
</div>
