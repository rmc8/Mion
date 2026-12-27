<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Badge } from '$lib/components/ui/badge';
	import * as Card from '$lib/components/ui/card';
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu';
	import { Button } from '$lib/components/ui/button';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { Spinner } from '$lib/components/ui/spinner';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import {
		apiRequest,
		authStore,
		type Episode,
		type OnboardingStatus,
		type Podcast
	} from '$lib/api/client.svelte';
	import HomeAuthPanel from './components/HomeAuthPanel.svelte';
	import { player, playEpisode } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';
	import ListStartIcon from '@lucide/svelte/icons/list-start';
	import HeartIcon from '@lucide/svelte/icons/heart';
	import MoreHorizontalIcon from '@lucide/svelte/icons/more-horizontal';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import InfoIcon from '@lucide/svelte/icons/info';
	import CheckIcon from '@lucide/svelte/icons/check';
	import OnboardingChecklist from './components/OnboardingChecklist.svelte';

	const t = $derived(messages());

	let apiVersion = $state<string | null>(null);
	let statusError = $state<string | null>(null);
	let needsSetup = $state(false);
	let episodes = $state.raw<Episode[]>([]);
	let episodesLoading = $state(false);
	let loadingMore = $state(false);
	let hasMore = $state(true);
	let sentinelEl = $state<HTMLDivElement | null>(null);
	const PAGE_SIZE = 30;
	const MAX_HOME_EPISODES = 200;
	let startingBatch = $state(false);
	let onboarding = $state<OnboardingStatus | null>(null);
	let onboardingDismissed = $state(false);
	let continueEpisode = $state<Episode | null>(null);
	let queueCount = $state(0);
	let refreshingFeeds = $state(false);

	async function refreshFeeds() {
		if (refreshingFeeds || !authStore.token) return;
		refreshingFeeds = true;
		try {
			const podcasts = await apiRequest<Podcast[]>('/api/v1/podcasts');
			const targets = podcasts.filter((podcast) => podcast.subscribed !== false && !podcast.is_local);
			let next = 0;
			let failed = false;
			const worker = async () => {
				while (next < targets.length) {
					const podcast = targets[next];
					next += 1;
					if (!podcast) continue;
					try {
						await apiRequest(`/api/v1/podcasts/${podcast.id}/refresh`, { method: 'POST' });
					} catch {
						failed = true;
					}
				}
			};
			await Promise.all(Array.from({ length: Math.min(4, targets.length) }, worker));
			await Promise.all([loadEpisodes(), loadPriority()]);
			if (failed) toast.error(t.errors.NETWORK_ERROR);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			refreshingFeeds = false;
		}
	}

	const priorityLabels = $derived({
		continue: t.home.continueListening,
		newEpisodes: t.home.newEpisodes,
		queue: t.home.playbackQueue,
		nothing: t.home.nothingInProgress
	});

	async function loadPriority() {
		if (!authStore.token) return;
		try {
			const inProgress = await apiRequest<Episode[]>('/api/v1/episodes?status=in_progress&limit=1');
			continueEpisode = inProgress[0] ?? null;
		} catch {
			continueEpisode = null;
		}
		try {
			const queue = await apiRequest<{ items: { episode: Episode }[] }>('/api/v1/queue');
			queueCount = queue.items.length;
		} catch {
			queueCount = 0;
		}
	}

	async function loadOnboarding() {
		if (!authStore.token) {
			onboarding = null;
			return;
		}
		try {
			onboarding = await apiRequest<OnboardingStatus>('/api/v1/onboarding');
		} catch {
			onboarding = null;
		}
	}

	function dismissOnboarding() {
		onboardingDismissed = true;
		try {
			localStorage.setItem('mion-onboarding-dismissed', '1');
		} catch {
			// ignore storage errors
		}
	}

	async function handleAuthenticated() {
		await loadEpisodes();
		await loadOnboarding();
		await loadPriority();
	}

	const todayEpisodes = $derived.by(() => {
		const now = new Date();
		return episodes.filter((ep) => {
			if (!ep.published_at) return false;
			const date = new Date(ep.published_at);
			return (
				date.getFullYear() === now.getFullYear() &&
				date.getMonth() === now.getMonth() &&
				date.getDate() === now.getDate()
			);
		});
	});
	const batchEpisodes = $derived(
		todayEpisodes.length >= 5 ? todayEpisodes : episodes.slice(0, 5)
	);

	async function playBatch() {
		if (batchEpisodes.length === 0) return;
		startingBatch = true;
		try {
			await apiRequest('/api/v1/queue', { method: 'DELETE' });
			// Enqueue in order so the first episode plays first.
			for (const ep of batchEpisodes) {
				await apiRequest('/api/v1/queue', {
					method: 'POST',
					body: JSON.stringify({ episode_id: ep.id, mode: 'append' })
				});
			}
			const first = batchEpisodes[0];
			if (first) playEpisode(first);
			toast(
				`${batchEpisodes.length}${i18n.locale === 'ja' ? t.home.queuedTodayToast : ` ${t.home.queuedTodayToast}`}`
			);
		} catch {
			// ignore transient errors
		} finally {
			startingBatch = false;
		}
	}
	async function loadEpisodes() {
		episodesLoading = true;
		try {
			const batch = await apiRequest<Episode[]>(`/api/v1/episodes?limit=${PAGE_SIZE}&offset=0`);
			episodes = batch;
			hasMore = batch.length === PAGE_SIZE && batch.length < MAX_HOME_EPISODES;
		} catch {
			episodes = [];
			hasMore = false;
		} finally {
			episodesLoading = false;
		}
	}

	async function loadHome() {
		const versionTask = (async () => {
				try {
				const res = await fetch(withBase('/api/v1/version'));
				if (!res.ok) throw new Error(`HTTP ${res.status}`);
				const data = await res.json();
				if (typeof data.mion !== 'string' || !data.mion) throw new Error('missing mion version');
				apiVersion = data.mion;
			} catch (err) {
				statusError = err instanceof Error ? err.message : t.home.unavailable;
			}
		})();

		const episodesTask = authStore.token
			? loadEpisodes()
			: (async () => {
					try {
						const setup = await apiRequest<{ needs_setup: boolean }>('/api/v1/setup/status');
						needsSetup = setup.needs_setup;
					} catch {
						// ignore when server unreachable
					}
				})();

		await Promise.all([versionTask, episodesTask]);
		if (authStore.token) await loadPriority();
	}

	async function toggleFavorite(episode: Episode) {
		const next = !episode.is_favorited;
		try {
			await apiRequest(`/api/v1/episodes/${episode.id}/favorite`, {
				method: next ? 'POST' : 'DELETE'
			});
			episodes = episodes.map((e) => (e.id === episode.id ? { ...e, is_favorited: next } : e));
		} catch {
			// ignore transient errors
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
			episodes = episodes.map((e) =>
				e.id === episode.id ? { ...e, completed: nextCompleted, position_seconds: targetPosition } : e
			);
		} catch {
			// ignore transient errors
		}
	}

	async function enqueue(episodeId: number, mode: 'play_next' | 'append') {
		try {
			await apiRequest('/api/v1/queue', {
				method: 'POST',
				body: JSON.stringify({ episode_id: episodeId, mode })
			});
		} catch {
			// ignore transient errors
		}
	}

	async function loadMoreEpisodes() {
		if (!authStore.token || loadingMore || episodesLoading || !hasMore) return;
		if (episodes.length >= MAX_HOME_EPISODES) {
			hasMore = false;
			return;
		}
		loadingMore = true;
		try {
			const nextLimit = Math.min(PAGE_SIZE, MAX_HOME_EPISODES - episodes.length);
			const batch = await apiRequest<Episode[]>(
				`/api/v1/episodes?limit=${nextLimit}&offset=${episodes.length}`
			);
			const seen = new Set(episodes.map((ep) => ep.id));
			const fresh = batch.filter((ep) => !seen.has(ep.id));
			episodes = [...episodes, ...fresh];
			hasMore = batch.length === nextLimit && episodes.length < MAX_HOME_EPISODES;
		} catch {
			hasMore = false;
		} finally {
			loadingMore = false;
		}
	}

	$effect(() => {
		if (!sentinelEl || !hasMore || !authStore.token) return;
		const observer = new IntersectionObserver(
			(entries) => {
				if (entries.some((entry) => entry.isIntersecting)) {
					void loadMoreEpisodes();
				}
			},
			{ rootMargin: '200px' }
		);
		observer.observe(sentinelEl);
		return () => observer.disconnect();
	});

	onMount(() => {
		try {
			onboardingDismissed = localStorage.getItem('mion-onboarding-dismissed') === '1';
		} catch {
			onboardingDismissed = false;
		}
		void loadHome();
		void loadOnboarding();
	});
</script>

<div class="flex flex-col gap-8">
	<div class="flex flex-wrap items-end justify-between gap-4 border-b border-border pb-4">
		<div class="flex flex-col gap-1">
			<h1 class="text-2xl font-semibold tracking-tight">Mion</h1>
			<p class="text-sm text-muted-foreground">{t.home.subtitle}</p>
		</div>

		<div class="flex items-center gap-2">
			{#if apiVersion}
				<Badge variant="secondary">{t.home.connected}</Badge>
				<span class="font-mono text-xs text-muted-foreground tabular-nums">Mion {apiVersion}</span>
			{:else if statusError}
				<Badge variant="destructive">{t.home.unavailable}</Badge>
			{/if}
		</div>
	</div>

	{#if !authStore.token}
		<HomeAuthPanel {needsSetup} onAuthenticated={handleAuthenticated} />
	{:else}
		{#if onboarding && !onboarding.completed && !onboardingDismissed}
			<OnboardingChecklist status={onboarding} onDismiss={dismissOnboarding} />
		{/if}

		<section class="grid gap-3 sm:grid-cols-3">
			<Card.Root class="gap-2 p-4">
				<span class="text-xs font-medium text-muted-foreground">{priorityLabels.continue}</span>
				{#if continueEpisode}
					<button
						type="button"
						class="text-start text-sm font-medium hover:underline"
						onclick={() => continueEpisode && playEpisode(continueEpisode)}
					>
						{continueEpisode.title}
					</button>
					<span class="truncate text-xs text-muted-foreground">
						{continueEpisode.podcast_title ?? ''}
					</span>
				{:else}
					<span class="text-xs text-muted-foreground">{priorityLabels.nothing}</span>
				{/if}
			</Card.Root>
			<Card.Root class="gap-0 p-0">
				<a href={withBase('/podcasts')} class="flex flex-col gap-2 p-4 transition-colors hover:bg-secondary/40">
					<span class="text-xs font-medium text-muted-foreground">{priorityLabels.newEpisodes}</span>
					<span class="text-lg font-semibold tabular-nums">{episodes.length}</span>
				</a>
			</Card.Root>
			<Card.Root class="gap-0 p-0">
				<a href={withBase('/queue')} class="flex flex-col gap-2 p-4 transition-colors hover:bg-secondary/40">
					<span class="text-xs font-medium text-muted-foreground">{priorityLabels.queue}</span>
					<span class="text-lg font-semibold tabular-nums">{queueCount}</span>
				</a>
			</Card.Root>
		</section>

		<section class="flex flex-col gap-3">
			<div class="flex flex-wrap items-center justify-between gap-2">
				<h2 class="text-sm font-medium text-muted-foreground">{t.home.recentEpisodes}</h2>
				<div class="flex items-center gap-2">
					<Button
						size="sm"
						variant="outline"
						disabled={refreshingFeeds}
						onclick={() => void refreshFeeds()}
					>
						{#if refreshingFeeds}
							<Spinner data-icon="inline-start" />
						{:else}
							<RefreshCwIcon data-icon="inline-start" />
						{/if}
						{t.common.refresh}
					</Button>
					{#if batchEpisodes.length > 0}
						<Button size="sm" variant="outline" disabled={startingBatch} onclick={() => void playBatch()}>
							<PlayIcon data-icon="inline-start" />
							{todayEpisodes.length > 0 ? t.home.playToday : t.home.playLatest}
						</Button>
					{/if}
				</div>
			</div>

			{#if episodesLoading}
				<div class="flex flex-col divide-y divide-border border-y border-border">
					{#each [0, 1, 2, 3, 4] as row (row)}
						<div class="flex items-center gap-3 py-3">
							<Skeleton class="size-12 shrink-0 rounded-md" />
							<div class="flex flex-1 flex-col gap-2">
								<Skeleton class="h-4 w-3/5" />
								<Skeleton class="h-3 w-1/3" />
							</div>
						</div>
					{/each}
				</div>
			{:else if episodes.length === 0}
				<div class="flex flex-col items-start gap-3 border-t border-border py-8">
					<p class="text-sm text-muted-foreground">{t.home.noEpisodes}</p>
					<div class="flex flex-wrap gap-2">
						<Button href={withBase('/discover')} size="sm" variant="outline">{t.nav.discover}</Button>
						<Button href={withBase('/podcasts')} size="sm" variant="ghost">{t.nav.podcasts}</Button>
					</div>
				</div>
			{:else}
				<ul class="divide-y divide-border border-y border-border">
					{#each episodes as episode (episode.id)}
						<li class="flex items-center justify-between gap-4 py-3 transition-colors hover:bg-muted/40">
							<div class="flex min-w-0 items-center gap-3">
								{#if episode.image_url}
									<a href={withBase(`/episodes/${episode.id}`)} class="shrink-0 hover:opacity-85">
										<img
											src={episode.image_url}
											alt=""
											loading="lazy"
											decoding="async"
											class="size-12 rounded-md object-cover"
										/>
									</a>
								{:else}
									<a href={withBase(`/episodes/${episode.id}`)} class="size-12 shrink-0 rounded-md bg-secondary hover:opacity-85" aria-label={episode.title}></a>
								{/if}

								<div class="flex min-w-0 flex-col gap-0.5">
									<div class="flex min-w-0 items-center gap-1.5">
										{#if player.current?.id === episode.id}
											<span class="size-2 shrink-0 rounded-full bg-primary" aria-hidden="true"></span>
										{/if}
										<a href={withBase(`/episodes/${episode.id}`)} class="truncate text-sm font-medium hover:underline">
											{episode.title}
										</a>
										{#if episode.is_favorited}
											<HeartIcon
												class="size-3 shrink-0 fill-current text-muted-foreground"
												aria-label={t.podcasts.favorites}
											/>
										{/if}
									</div>
									<div class="flex items-center gap-2 text-xs text-muted-foreground">
										{#if episode.podcast_title}
											<span class="truncate">{episode.podcast_title}</span>
										{/if}
										{#if episode.completed}
											<Badge variant="secondary" class="h-5 px-1.5 text-xs">
												{t.episode.statusCompleted}
											</Badge>
										{:else if episode.duration_seconds && (episode.position_seconds ?? 0) > 0}
											<span class="shrink-0 font-mono tabular-nums">
												{i18n.locale === 'ja'
													? `${t.episode.remainingPrefix} ${formatDuration(Math.max(0, episode.duration_seconds - (episode.position_seconds ?? 0)))}`
													: `${formatDuration(Math.max(0, episode.duration_seconds - (episode.position_seconds ?? 0)))} ${t.episode.remainingPrefix}`}
											</span>
										{:else if episode.duration_seconds}
											<span class="shrink-0 font-mono tabular-nums">
												{formatDuration(episode.duration_seconds)}
											</span>
										{/if}
									</div>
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
									onclick={() => void enqueue(episode.id, 'append')}
									aria-label={t.home.addToQueue}
									title={t.home.addToQueue}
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
											<DropdownMenu.Item onSelect={() => void enqueue(episode.id, 'play_next')}>
												<ListStartIcon />
												{t.home.playNext}
											</DropdownMenu.Item>
											<DropdownMenu.Item onSelect={() => void toggleCompleted(episode)}>
												<CheckIcon />
												{episode.completed ? t.episode.markUnplayed : t.episode.markCompleted}
											</DropdownMenu.Item>
											<DropdownMenu.Item onSelect={() => void toggleFavorite(episode)}>
												<HeartIcon class={episode.is_favorited ? 'fill-current' : ''} />
												{episode.is_favorited ? t.podcasts.unfavorite : t.podcasts.favorite}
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

				{#if loadingMore}
					<div class="flex items-center gap-3 py-3">
						<Skeleton class="size-12 shrink-0 rounded-md" />
						<div class="flex flex-1 flex-col gap-2">
							<Skeleton class="h-4 w-2/3" />
							<Skeleton class="h-3 w-1/3" />
						</div>
					</div>
				{/if}

				{#if hasMore}
					<div bind:this={sentinelEl} class="h-1" aria-hidden="true"></div>
				{/if}
			{/if}
		</section>
	{/if}
</div>
