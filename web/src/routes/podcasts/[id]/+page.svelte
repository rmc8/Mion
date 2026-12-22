<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { page } from '$app/state';
	import { toast } from 'svelte-sonner';
	import * as Tabs from '$lib/components/ui/tabs';
	import * as Select from '$lib/components/ui/select';
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import { Label } from '$lib/components/ui/label';
	import { Switch } from '$lib/components/ui/switch';
	import { Badge } from '$lib/components/ui/badge';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		apiRequestWithTotal,
		authStore,
		type Episode,
		type Podcast,
		type PodcastDetailResponse,
		type PodcastPerson,
		type PodcastSetting
	} from '$lib/api/client.svelte';
	import {
		followPerson,
		isPersonFollowed,
		loadPersonFollows,
		unfollowPersonKey
	} from '$lib/stores/personFollows.svelte';
	import { personKey } from '$lib/utils/persons';
	import { player, playEpisode } from '$lib/stores/player.svelte';
	import {
		canUseOfflineStorage,
		downloadEpisodeOffline,
		isEpisodeOffline,
		removeOfflineEpisode
	} from '$lib/offline/downloads.svelte';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import SearchIcon from '@lucide/svelte/icons/search';
	import XIcon from '@lucide/svelte/icons/x';
	import ChevronLeftIcon from '@lucide/svelte/icons/chevron-left';
	import ChevronRightIcon from '@lucide/svelte/icons/chevron-right';
	import HeartIcon from '@lucide/svelte/icons/heart';
	import MoreHorizontalIcon from '@lucide/svelte/icons/more-horizontal';
	import InfoIcon from '@lucide/svelte/icons/info';
	import HardDriveDownloadIcon from '@lucide/svelte/icons/hard-drive-download';
	import CheckIcon from '@lucide/svelte/icons/check';
	import PodcastMetadataDialog from '$lib/components/PodcastMetadataDialog.svelte';

	const PAGE_SIZE = 20;

	const t = $derived(messages());
	const podcastId = $derived(Number(page.params.id));

	let podcast = $state<Podcast | null>(null);
	let podcastFavorited = $state(false);
	let episodes = $state<Episode[]>([]);
	let showEpisodeCount = $state(0);
	let filteredTotal = $state(0);
	let searchInput = $state('');
	let appliedQuery = $state('');
	let sortOrder = $state<'newest' | 'oldest' | 'longest' | 'shortest' | 'title'>('newest');
	let statusFilter = $state<'all' | 'unplayed' | 'in_progress' | 'completed'>('all');
	let favoritesOnly = $state(false);
	let currentPage = $state(1);
	let episodesLoading = $state(false);
	let setting = $state<PodcastSetting>({
		auto_download: false,
		auto_queue_mode: 'none',
		auto_cleanup_days: null,
		keep_latest: null,
		min_duration_seconds: null,
		max_duration_seconds: null,
		exclude_keywords: null,
		playback_speed: 1,
		skip_intro_seconds: 0,
		skip_outro_seconds: 0,
		resume_rewind_seconds: 3
	});
	let loading = $state(true);
	let refreshing = $state(false);
	let sharingBusy = $state(false);
	let rescanning = $state(false);
	let savedNotice = $state(false);
	let error = $state<string | null>(null);
	let descriptionExpanded = $state(false);
	let episodesTopEl = $state<HTMLDivElement | null>(null);
	let selectedEpisodeIds = $state<Set<number>>(new Set());
	let bulkBusy = $state(false);

	const canManageLibrary = $derived(
		authStore.user?.role === 'admin' || authStore.user?.role === 'manager'
	);
	const isSubscribed = $derived(podcast?.subscribed !== false);
	const allOnPageSelected = $derived(
		episodes.length > 0 && episodes.every((episode) => selectedEpisodeIds.has(episode.id))
	);

	const canToggleDescription = $derived(
		Boolean(
			podcast?.description_plain &&
				(podcast.description_plain.length > 140 || podcast.description_plain.includes('\n'))
		)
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
	const autoQueueOptions = $derived([
		{ value: 'none', label: 'OFF' },
		{ value: 'play_next', label: t.home.playNext },
		{ value: 'append', label: t.home.addToQueue }
	]);
	const sortLabel = $derived(sortOptions.find((o) => o.value === sortOrder)?.label ?? t.podcasts.sortNewest);
	const statusOptions = $derived([
		{ value: 'all', label: t.episode.statusAll },
		{ value: 'unplayed', label: t.episode.statusUnplayed },
		{ value: 'in_progress', label: t.episode.statusInProgress },
		{ value: 'completed', label: t.episode.statusCompleted }
	]);
	const statusLabel = $derived(statusOptions.find((o) => o.value === statusFilter)?.label ?? t.episode.statusAll);
	const autoQueueLabel = $derived(autoQueueOptions.find((o) => o.value === setting.auto_queue_mode)?.label ?? 'OFF');

	async function fetchEpisodes(silent = false) {
		if (!authStore.token || !Number.isFinite(podcastId)) return;
		if (!silent) episodesLoading = true;
		error = null;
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
				showEpisodeCount = result.total;
			}
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			if (!silent) episodesLoading = false;
		}
	}

	async function load(silent = false) {
		if (!authStore.token || !Number.isFinite(podcastId)) {
			loading = false;
			return;
		}
		if (!silent) loading = true;
		error = null;
		try {
			const [detail] = await Promise.all([
				apiRequest<PodcastDetailResponse>(`/api/v1/podcasts/${podcastId}`),
				fetchEpisodes(silent)
			]);
			podcast = detail.podcast;
			setting = detail.settings;
			podcastFavorited = Boolean(detail.is_favorited);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			if (!silent) loading = false;
		}
	}

	async function rescanLocal() {
		if (rescanning) return;
		rescanning = true;
		error = null;
		try {
			await apiRequest(`/api/v1/podcasts/${podcastId}/local/rescan`, { method: 'POST' });
			await load(true);
			toast(t.local.rescanDone);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			rescanning = false;
		}
	}

	async function refreshFeed() {
		refreshing = true;
		error = null;
		try {
			await apiRequest(`/api/v1/podcasts/${podcastId}/refresh`, { method: 'POST' });
			await load(true);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			refreshing = false;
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

	async function togglePodcastFavorite() {
		const next = !podcastFavorited;
		try {
			await apiRequest(`/api/v1/podcasts/${podcastId}/favorite`, {
				method: next ? 'POST' : 'DELETE'
			});
			podcastFavorited = next;
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function toggleShared(next: boolean) {
		if (sharingBusy) return;
		sharingBusy = true;
		try {
			const updated = await apiRequest<{ id: number; is_shared: boolean }>(
				`/api/v1/podcasts/${podcastId}/sharing`,
				{ method: 'PATCH', body: JSON.stringify({ shared: next }) }
			);
			if (podcast) {
				podcast = { ...podcast, is_shared: updated.is_shared };
			}
			toast(t.podcasts.shareUpdated);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			sharingBusy = false;
		}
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
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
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
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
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

	async function enqueue(episodeId: number) {
		await apiRequest('/api/v1/queue', {
			method: 'POST',
			body: JSON.stringify({ episode_id: episodeId, mode: 'play_next' })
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
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function downloadEpisode(episodeId: number) {
		error = null;
		try {
			await apiRequest(`/api/v1/episodes/${episodeId}/download`, { method: 'POST' });
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function unsubscribePodcast() {
		const target = podcast;
		error = null;
		try {
			await apiRequest(`/api/v1/subscriptions/${podcastId}`, { method: 'DELETE' });
			if (target) {
				toast(target.title, {
					description: t.podcasts.unsubscribed,
					action: {
						label: t.podcasts.undo,
						onClick: () => {
							void apiRequest('/api/v1/podcasts', {
								method: 'POST',
								body: JSON.stringify({ rss_url: target.rss_url })
							}).then(() => goto(withBase(`/podcasts/${target.id}`)));
						}
					}
				});
			}
			await goto(withBase('/podcasts'));
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function saveSettings(event: SubmitEvent) {
		event.preventDefault();
		savedNotice = false;
		error = null;
		try {
			const updated = await apiRequest<PodcastSetting>(`/api/v1/podcasts/${podcastId}/settings`, {
				method: 'PATCH',
				body: JSON.stringify(setting)
			});
			setting = updated;
			savedNotice = true;
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function togglePersonFollow(person: PodcastPerson) {
		try {
			if (isPersonFollowed(person)) {
				await unfollowPersonKey(personKey(person.name, person.href));
				toast(t.hosts.unfollowed);
			} else {
				await followPerson(person);
				toast(t.hosts.followed);
			}
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	onMount(() => {
		void load();
		void loadPersonFollows();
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

<div class="flex flex-col gap-6">
	<a
		href={withBase('/podcasts')}
		class="inline-flex w-fit items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground"
	>
		<ArrowLeftIcon class="cn-rtl-flip size-4" />
		<span>{t.podcasts.backToList}</span>
	</a>

	{#if loading}
		<div class="flex flex-col gap-6">
			<div class="flex flex-col gap-4 border-b border-border pb-6 sm:flex-row">
				<Skeleton class="size-24 rounded-md sm:size-28" />
				<div class="flex flex-1 flex-col gap-2">
					<Skeleton class="h-7 w-1/2" />
					<Skeleton class="h-4 w-32" />
					<Skeleton class="h-4 w-full max-w-xl" />
				</div>
			</div>
			<div class="flex flex-col divide-y divide-border border-y border-border">
				{#each [0, 1, 2, 3, 4] as row (row)}
					<div class="flex items-center gap-3 py-3">
						<Skeleton class="h-4 w-3/5" />
						<Skeleton class="ms-auto h-4 w-16" />
					</div>
				{/each}
			</div>
		</div>
	{:else if error && !podcast}
		<p class="text-sm text-destructive">{error}</p>
	{:else if podcast}
		<div class="flex flex-col gap-4 border-b border-border pb-6 sm:flex-row sm:items-start">
			{#if podcast.image_url}
				<img
					src={podcast.image_url}
					alt=""
					decoding="async"
					fetchpriority="high"
					class="size-24 shrink-0 rounded-md object-cover sm:size-28"
				/>
			{:else}
				<div class="size-24 shrink-0 rounded-md bg-secondary sm:size-28"></div>
			{/if}

			<div class="flex min-w-0 flex-1 flex-col gap-2">
				<div class="flex flex-wrap items-start justify-between gap-2">
					<div class="flex min-w-0 flex-col gap-0.5">
						<h1 class="text-2xl font-semibold tracking-tight">{podcast.title}</h1>
						{#if podcast.author}
							<p class="text-sm text-muted-foreground">{podcast.author}</p>
						{/if}
					</div>
					<div class="flex flex-wrap items-center gap-1 sm:gap-1.5">
						{#if podcast.is_local}
							<Badge variant="secondary">{t.local.localBadge}</Badge>
						{/if}
						{#if podcast.is_shared}
							<Badge variant="secondary">{t.podcasts.shared}</Badge>
						{/if}
						{#if canManageLibrary}
							<PodcastMetadataDialog podcast={podcast} onSaved={() => load(true)} />
							<Button
								size="sm"
								variant={podcast.is_shared ? 'secondary' : 'outline'}
								disabled={sharingBusy}
								aria-pressed={Boolean(podcast?.is_shared)}
								onclick={() => void toggleShared(!podcast?.is_shared)}
							>
								{podcast.is_shared ? t.podcasts.unshare : t.podcasts.shareWithAll}
							</Button>
						{/if}
						<Button
							size="sm"
							variant={podcastFavorited ? 'secondary' : 'outline'}
							onclick={() => void togglePodcastFavorite()}
							aria-pressed={podcastFavorited}
						>
							<HeartIcon data-icon="inline-start" class={podcastFavorited ? 'fill-current' : ''} />
							{podcastFavorited ? t.podcasts.unfavorite : t.podcasts.favorite}
						</Button>
						{#if podcast.is_local}
							{#if canManageLibrary}
								<Button size="sm" variant="outline" disabled={rescanning} onclick={() => void rescanLocal()}>
									<RefreshCwIcon data-icon="inline-start" class={rescanning ? 'animate-spin' : ''} />
									{t.local.rescan}
								</Button>
							{/if}
						{:else if isSubscribed || canManageLibrary}
							<Button size="sm" variant="outline" disabled={refreshing} onclick={refreshFeed}>
								<RefreshCwIcon data-icon="inline-start" class={refreshing ? 'animate-spin' : ''} />
								{t.podcasts.refreshAll}
							</Button>
						{/if}
						{#if isSubscribed}
							<Button size="sm" variant="ghost" onclick={() => void unsubscribePodcast()}>
								{t.podcasts.unsubscribe}
							</Button>
						{/if}
					</div>
				</div>

				{#if podcast.description_plain}
					<div class="flex flex-col items-start gap-1">
						<p
							class={descriptionExpanded
								? 'whitespace-pre-wrap text-sm leading-relaxed text-muted-foreground'
								: 'line-clamp-3 text-sm leading-relaxed text-muted-foreground'}
						>
							{podcast.description_plain}
						</p>
						{#if canToggleDescription}
							<Button
								size="sm"
								variant="link"
								class="h-auto p-0 text-xs"
								aria-expanded={descriptionExpanded}
								onclick={() => (descriptionExpanded = !descriptionExpanded)}
							>
								{descriptionExpanded ? t.podcasts.showLess : t.podcasts.showMore}
							</Button>
						{/if}
					</div>
				{/if}
				{#if (podcast.live_items?.length ?? 0) > 0 || (podcast.persons?.length ?? 0) > 0 || (podcast.funding?.length ?? 0) > 0 || (podcast.value?.recipients.length ?? 0) > 0}
					<div class="flex max-w-2xl flex-col gap-3 text-xs text-muted-foreground">
						{#each podcast.live_items ?? [] as live (live.guid + (live.start ?? ''))}
							{#if live.status === 'live'}
								<div class="flex flex-wrap items-center gap-2 text-sm">
									<span class="size-2 shrink-0 rounded-full bg-destructive" aria-hidden="true"></span>
									<span class="font-medium text-foreground">{live.title ?? live.guid}</span>
									{#if live.content_link}
										<a
											href={live.content_link}
											target="_blank"
											rel="noopener noreferrer"
											class="text-xs underline decoration-primary/40 underline-offset-2 hover:text-foreground"
										>
											{t.common.play}
										</a>
									{/if}
								</div>
							{/if}
						{/each}
						{#if (podcast.persons?.length ?? 0) > 0}
							<div class="flex flex-col gap-1.5">
								<span>{t.local.hosts}</span>
								<ul class="flex max-w-sm flex-col gap-1">
									{#each podcast.persons ?? [] as person (person.name + (person.href ?? ''))}
										<li class="flex items-center gap-2">
											{#if person.href}
												<a
													href={person.href}
													target="_blank"
													rel="noopener noreferrer"
													class="truncate text-sm font-medium text-foreground hover:underline"
												>
													{person.name}
												</a>
											{:else}
												<span class="truncate text-sm font-medium text-foreground">{person.name}</span>
											{/if}
											{#if person.role}
												<span class="font-mono text-xs">{person.role}</span>
											{/if}
											<Button
												size="xs"
												variant={isPersonFollowed(person) ? 'ghost' : 'outline'}
												class="ms-auto"
												aria-pressed={isPersonFollowed(person)}
												onclick={() => void togglePersonFollow(person)}
											>
												{isPersonFollowed(person) ? t.hosts.following : t.hosts.follow}
											</Button>
										</li>
									{/each}
								</ul>
							</div>
						{/if}
						{#if (podcast.funding?.length ?? 0) > 0 || (podcast.value?.recipients.length ?? 0) > 0}
							<div class="flex flex-col gap-1.5">
								<span>{t.local.funding}</span>
								<div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
									{#each podcast.funding ?? [] as item}
										<a
											href={item.url}
											target="_blank"
											rel="noopener noreferrer"
											class="underline decoration-primary/40 underline-offset-2 hover:text-foreground"
										>
											{item.message || item.url}
										</a>
									{/each}
									{#each podcast.value?.recipients ?? [] as recipient}
										<span class="text-muted-foreground" title={recipient.address ?? undefined}>
											{recipient.name ?? recipient.address ?? ''}
										</span>
									{/each}
								</div>
							</div>
						{/if}
					</div>
				{/if}
			</div>
		</div>

		{#if error}
			<p class="text-sm text-destructive">{error}</p>
		{/if}

		<Tabs.Root value="episodes" class="flex flex-col gap-4">
			<Tabs.List class="w-fit">
				<Tabs.Trigger value="episodes">
					{t.podcasts.tabEpisodes}
					<span class="ms-1.5 font-mono text-xs text-muted-foreground tabular-nums">
						{i18n.locale === 'ja' ? `${showEpisodeCount}${t.common.episodes}` : `${showEpisodeCount} ${t.common.episodes}`}
					</span>
				</Tabs.Trigger>
				<Tabs.Trigger value="settings">{t.podcasts.tabSettings}</Tabs.Trigger>
			</Tabs.List>

			<Tabs.Content value="episodes" class="flex flex-col gap-4">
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
							<Select.Trigger class="w-28" aria-label="Filter status">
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
							<Select.Trigger class="w-36" aria-label="Sort episodes">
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
							<li class="flex items-center justify-between gap-4 py-3 transition-colors hover:bg-muted/40">
								<div class="flex min-w-0 items-center gap-3">
									<input
										type="checkbox"
										class="size-4 shrink-0 accent-primary"
										checked={selectedEpisodeIds.has(episode.id)}
										onchange={() => toggleEpisodeSelected(episode.id)}
										aria-label={`${t.episode.selectAll}: ${episode.title}`}
									/>
									<span
										class="size-2 shrink-0 rounded-full {player.current?.id === episode.id
											? 'bg-primary'
											: 'bg-transparent'}"
										aria-hidden="true"
									></span>
									<div class="flex min-w-0 flex-col gap-0.5">
										<div class="flex min-w-0 items-center gap-1.5">
											<a href={withBase(`/episodes/${episode.id}`)} class="truncate text-sm font-medium hover:underline">
												{episode.title}
											</a>
											{#if episode.is_favorited}
												<HeartIcon
													class="size-3 shrink-0 fill-current text-muted-foreground"
													aria-label={t.podcasts.favorites}
												/>
											{/if}
											{#if isEpisodeOffline(episode.id)}
												<CheckIcon
													class="size-3 shrink-0 text-muted-foreground"
													aria-label={t.episode.savedOffline}
												/>
											{/if}
										</div>
										<div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
											{#if episode.published_at}
												<span class="tabular-nums">{formatDate(episode.published_at, i18n.locale)}</span>
											{/if}
											{#if episode.completed}
												<Badge variant="secondary" class="h-5 px-1.5 text-xs">
													{t.episode.statusCompleted}
												</Badge>
											{:else if episode.duration_seconds && (episode.position_seconds ?? 0) > 0}
												<span class="font-mono tabular-nums">
													{i18n.locale === 'ja'
														? `${t.episode.remainingPrefix} ${formatDuration(Math.max(0, episode.duration_seconds - (episode.position_seconds ?? 0)))}`
														: `${formatDuration(Math.max(0, episode.duration_seconds - (episode.position_seconds ?? 0)))} ${t.episode.remainingPrefix}`}
												</span>
											{:else if episode.duration_seconds}
												<span class="font-mono tabular-nums">
													{formatDuration(episode.duration_seconds)}
												</span>
											{/if}
										</div>
										{#if !episode.completed && episode.duration_seconds && (episode.position_seconds ?? 0) > 0}
											<div class="mt-1 h-0.5 w-32 overflow-hidden rounded-full bg-foreground/15">
												<div
													class="h-full bg-primary"
													style="width: {Math.min(100, ((episode.position_seconds ?? 0) / episode.duration_seconds) * 100)}%"
												></div>
											</div>
										{/if}
									</div>
								</div>

								<div class="flex shrink-0 items-center gap-1">
									<Button
										size="icon-sm"
										variant="ghost"
										onclick={() => playEpisode(episode)}
										aria-label={t.common.play}
									>
										<PlayIcon />
									</Button>
									<Button
										size="icon-sm"
										variant="ghost"
										onclick={() => void enqueue(episode.id)}
										aria-label={t.home.playNext}
									>
										<ListPlusIcon />
									</Button>
									<DropdownMenu.Root>
										<DropdownMenu.Trigger>
											{#snippet child({ props })}
												<Button
													{...props}
													size="icon-sm"
													variant="ghost"
													aria-label={t.episode.moreActions}
												>
													<MoreHorizontalIcon />
												</Button>
											{/snippet}
										</DropdownMenu.Trigger>
										<DropdownMenu.Content align="end" class="w-44">
											<DropdownMenu.Group>
												<DropdownMenu.Item onSelect={() => void toggleEpisodeFavorite(episode)}>
													<HeartIcon class={episode.is_favorited ? 'fill-current' : ''} />
													{episode.is_favorited ? t.podcasts.unfavorite : t.podcasts.favorite}
												</DropdownMenu.Item>
												<DropdownMenu.Item onSelect={() => void toggleCompleted(episode)}>
													<CheckIcon />
													{episode.completed ? t.episode.markUnplayed : t.episode.markCompleted}
												</DropdownMenu.Item>
												<DropdownMenu.Item onSelect={() => void toggleOffline(episode)}>
													{#if isEpisodeOffline(episode.id)}
														<CheckIcon />
														{t.episode.removeOffline}
													{:else}
														<HardDriveDownloadIcon />
														{t.episode.saveOffline}
													{/if}
												</DropdownMenu.Item>
												<DropdownMenu.Item onSelect={() => void downloadEpisode(episode.id)}>
													<DownloadIcon />
													{t.home.download}
												</DropdownMenu.Item>
												<DropdownMenu.Item>
													{#snippet child({ props })}
														<a {...props} href={withBase(`/episodes/${episode.id}`)}>
															<InfoIcon />
															{t.episode.viewDetails}
														</a>
													{/snippet}
												</DropdownMenu.Item>
											</DropdownMenu.Group>
										</DropdownMenu.Content>
									</DropdownMenu.Root>
								</div>
							</li>
						{/each}
					</ul>

					<div class="pt-1">
						{@render pager(true)}
					</div>
				{/if}
			</Tabs.Content>

			<Tabs.Content value="settings">
				<form class="flex max-w-lg flex-col divide-y divide-border border-y border-border" onsubmit={saveSettings}>
					<div class="flex items-center justify-between gap-4 py-3.5">
						<Label for="ps-speed">{t.settings.playbackSpeed}</Label>
						<Input
							id="ps-speed"
							type="number"
							step="0.05"
							min="0.5"
							max="3"
							class="w-24 font-mono tabular-nums"
							bind:value={setting.playback_speed}
						/>
					</div>

					<div class="flex items-center justify-between gap-4 py-3.5">
						<Label for="ps-intro">{t.podcasts.skipIntro}</Label>
						<Input
							id="ps-intro"
							type="number"
							min="0"
							class="w-24 font-mono tabular-nums"
							bind:value={setting.skip_intro_seconds}
						/>
					</div>

					<div class="flex items-center justify-between gap-4 py-3.5">
						<Label for="ps-outro">{t.podcasts.skipOutro}</Label>
						<Input
							id="ps-outro"
							type="number"
							min="0"
							class="w-24 font-mono tabular-nums"
							bind:value={setting.skip_outro_seconds}
						/>
					</div>

					<div class="flex items-center justify-between gap-4 py-3.5">
						<Label for="ps-rewind">{t.podcasts.resumeRewind}</Label>
						<Input
							id="ps-rewind"
							type="number"
							min="0"
							max="60"
							class="w-24 font-mono tabular-nums"
							bind:value={setting.resume_rewind_seconds}
						/>
					</div>

					<div class="flex items-center justify-between gap-4 py-3.5">
						<Label for="ps-queue">{t.podcasts.autoQueue}</Label>
						<Select.Root
							type="single"
							value={setting.auto_queue_mode}
							onValueChange={(value) => {
								setting.auto_queue_mode = value as typeof setting.auto_queue_mode;
							}}
						>
							<Select.Trigger id="ps-queue" class="w-40">
								{autoQueueLabel}
							</Select.Trigger>
							<Select.Content>
								<Select.Group>
									{#each autoQueueOptions as opt (opt.value)}
										<Select.Item value={opt.value} label={opt.label} />
									{/each}
								</Select.Group>
							</Select.Content>
						</Select.Root>
					</div>

					<div class="flex items-center justify-between gap-4 py-3.5">
						<Label for="ps-dl">{t.podcasts.autoDownload}</Label>
						<Switch id="ps-dl" bind:checked={setting.auto_download} />
					</div>

					<div class="flex items-center justify-between gap-4 py-3.5">
						<Label for="ps-keep">{t.podcasts.keepLatest}</Label>
						<Input
							id="ps-keep"
							type="number"
							min="1"
							max="50"
							class="w-24 font-mono tabular-nums"
							bind:value={setting.keep_latest}
						/>
					</div>

					<div class="flex items-center justify-between gap-4 py-3.5">
						<Label for="ps-min">{t.podcasts.minDuration}</Label>
						<Input
							id="ps-min"
							type="number"
							min="0"
							class="w-28 font-mono tabular-nums"
							bind:value={setting.min_duration_seconds}
						/>
					</div>

					<div class="flex items-center justify-between gap-4 py-3.5">
						<Label for="ps-max">{t.podcasts.maxDuration}</Label>
						<Input
							id="ps-max"
							type="number"
							min="0"
							class="w-28 font-mono tabular-nums"
							bind:value={setting.max_duration_seconds}
						/>
					</div>

					<div class="flex items-center justify-between gap-4 py-3.5">
						<Label for="ps-clean">{t.podcasts.autoCleanupDays}</Label>
						<Input
							id="ps-clean"
							type="number"
							min="0"
							class="w-24 font-mono tabular-nums"
							bind:value={setting.auto_cleanup_days}
						/>
					</div>

					<div class="flex flex-col gap-2 py-3.5">
						<Label for="ps-exclude">{t.podcasts.excludeKeywords}</Label>
						<Input
							id="ps-exclude"
							placeholder={t.podcasts.excludeKeywordsPlaceholder}
							bind:value={setting.exclude_keywords}
						/>
					</div>

					<div class="flex items-center gap-3 py-4">
						<Button type="submit" size="sm">{t.common.save}</Button>
						{#if savedNotice}
							<span class="text-xs text-muted-foreground">{t.podcasts.saved}</span>
						{/if}
					</div>
				</form>
			</Tabs.Content>
		</Tabs.Root>
	{/if}
</div>
