<script lang="ts">
	import { onMount } from 'svelte';
	import { onSync } from '$lib/realtime.svelte';
	import { page } from '$app/state';
	import { toast } from 'svelte-sonner';
	import { Badge } from '$lib/components/ui/badge';
	import { Button } from '$lib/components/ui/button';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		type DownloadJob,
		type Episode,
		type PodcastPerson
	} from '$lib/api/client.svelte';
	import {
		followPerson,
		isPersonFollowed,
		loadPersonFollows,
		unfollowPersonKey
	} from '$lib/stores/personFollows.svelte';
	import { personKey } from '$lib/utils/persons';
	import { player, playEpisode, seekEpisodeTo, togglePlay } from '$lib/stores/player.svelte';
	import EpisodeBookmarksSection from './components/EpisodeBookmarksSection.svelte';
	import EpisodeSummarySection from './components/EpisodeSummarySection.svelte';
	import EpisodeTranscriptSection from './components/EpisodeTranscriptSection.svelte';
	import {
		canUseOfflineStorage,
		downloadEpisodeOffline,
		isEpisodeOffline,
		isEpisodeOfflineBusy,
		removeOfflineEpisode
	} from '$lib/offline/downloads.svelte';
	import { formatBytes, formatDate, formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import { tokenizeShowNotes } from '$lib/utils/show-notes';
	import PlaylistPicker from '$lib/components/PlaylistPicker.svelte';
	import ShareDialog from '$lib/components/ShareDialog.svelte';
	import EpisodeMetadataDialog from '$lib/components/EpisodeMetadataDialog.svelte';
	import EpisodeChaptersDialog from '$lib/components/EpisodeChaptersDialog.svelte';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';
	import ListStartIcon from '@lucide/svelte/icons/list-start';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import HeartIcon from '@lucide/svelte/icons/heart';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ExternalLinkIcon from '@lucide/svelte/icons/external-link';
	import { openEpisodeInExternalPlayer } from '$lib/external-player';

	const t = $derived(messages());
	const episodeId = $derived(Number(page.params.id));

	let episode = $state<Episode | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let downloadJob = $state<DownloadJob | null>(null);

	const downloadLabels = $derived(
		i18n.locale === 'ja'
			? { running: 'ダウンロード中', completed: 'ダウンロード完了', failed: 'ダウンロード失敗', cancelled: 'キャンセル済み', retry: '再試行' }
			: { running: 'Downloading', completed: 'Download complete', failed: 'Download failed', cancelled: 'Cancelled', retry: 'Retry' }
	);

	async function loadDownloadJob() {
		if (!authStore.token) return;
		try {
			const jobs = await apiRequest<DownloadJob[]>('/api/v1/jobs');
			downloadJob = jobs.find((job) => job.episode_id === episodeId) ?? null;
		} catch {
			// ignore transient errors
		}
	}

	const isCurrent = $derived(episode !== null && player.current?.id === episode.id);
	const canManageLibrary = $derived(
		authStore.user?.role === 'admin' || authStore.user?.role === 'manager'
	);
	const noteSegments = $derived(tokenizeShowNotes(episode?.description_plain ?? ''));

	async function load() {
		if (!authStore.token || !Number.isFinite(episodeId)) {
			loading = false;
			return;
		}
		loading = true;
		error = null;
		try {
			episode = await apiRequest<Episode>(`/api/v1/episodes/${episodeId}`);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			loading = false;
		}
	}

	async function toggleFavorite() {
		if (!episode) return;
		const next = !episode.is_favorited;
		try {
			await apiRequest(`/api/v1/episodes/${episode.id}/favorite`, {
				method: next ? 'POST' : 'DELETE'
			});
			episode = { ...episode, is_favorited: next };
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

	async function enqueue(mode: 'play_next' | 'append') {
		if (!episode) return;
		try {
			await apiRequest('/api/v1/queue', {
				method: 'POST',
				body: JSON.stringify({ episode_id: episode.id, mode })
			});
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function toggleCompleted() {
		if (!episode) return;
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
			episode = { ...episode, completed: nextCompleted, position_seconds: targetPosition };
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		}
	}

	async function toggleOfflineDownload() {
		if (!episode) return;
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

	async function openExternal() {
		if (!episode) return;
		try {
			await openEpisodeInExternalPlayer(episode.id);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	let processingBusy = $state<'detect' | 'cut' | null>(null);
	const processingLabels = $derived(
		i18n.locale === 'ja'
			? {
					detect: '広告を検出',
					cut: 'カット版を生成',
					detected: 'スキップ区間を更新しました',
					cutReady: 'カット版を生成しました',
					failed: '処理に失敗しました'
				}
			: {
					detect: 'Detect ads',
					cut: 'Generate cut',
					detected: 'Skip segments updated',
					cutReady: 'Cut audio generated',
					failed: 'Processing failed'
				}
	);

	async function detectAds() {
		if (!episode || processingBusy) return;
		processingBusy = 'detect';
		try {
			await apiRequest(`/api/v1/episodes/${episode.id}/skip-segments/detect`, { method: 'POST' });
			toast(processingLabels.detected);
		} catch (err) {
			toast.error(
				err instanceof ApiClientError ? translateError(err.code) : processingLabels.failed
			);
		} finally {
			processingBusy = null;
		}
	}

	async function generateCut() {
		if (!episode || processingBusy) return;
		processingBusy = 'cut';
		try {
			await apiRequest(`/api/v1/episodes/${episode.id}/cut`, { method: 'POST' });
			toast(processingLabels.cutReady);
		} catch (err) {
			toast.error(
				err instanceof ApiClientError ? translateError(err.code) : processingLabels.failed
			);
		} finally {
			processingBusy = null;
		}
	}

	async function downloadEpisode() {
		if (!episode) return;
		error = null;
		try {
			await apiRequest(`/api/v1/episodes/${episode.id}/download`, { method: 'POST' });
			await loadDownloadJob();
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			await loadDownloadJob();
		}
	}

	function handlePrimaryPlay() {
		if (!episode) return;
		if (isCurrent) {
			togglePlay();
		} else {
			playEpisode(episode);
		}
	}

	onMount(() => {
		let jobsTimer: number | null = null;
		void loadPersonFollows();
		void loadDownloadJob();
		const stopJobsSync = onSync((kind) => {
			if (kind === 'jobs') void loadDownloadJob();
		});
		jobsTimer = window.setInterval(() => {
			if (downloadJob?.status === 'running') void loadDownloadJob();
		}, 2000);
		void load().then(() => {
			if (!episode) return;
			const tParam = page.url.searchParams.get('t');
			const seconds = tParam !== null ? Number(tParam) : null;
			const validSeconds = seconds !== null && Number.isFinite(seconds) && seconds >= 0 ? seconds : null;
			const shouldPlay =
				page.url.searchParams.get('play') === '1' || page.url.searchParams.get('autoplay') === '1';
			if (shouldPlay) {
				playEpisode(episode, validSeconds ?? undefined);
			} else if (validSeconds !== null) {
				seekEpisodeTo(episode, validSeconds);
			}
		});
		return () => {
			if (jobsTimer !== null) window.clearInterval(jobsTimer);
			stopJobsSync();
		};
	});
</script>

<div class="flex flex-col gap-6">
	{#if episode}
		<a
			href={withBase(`/podcasts/${episode.podcast_id}`)}
			class="inline-flex w-fit items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground"
		>
			<ArrowLeftIcon class="cn-rtl-flip size-4" />
			<span>{episode.podcast_title ?? t.episode.backToShow}</span>
		</a>
	{:else}
		<a
			href={withBase('/podcasts')}
			class="inline-flex w-fit items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground"
		>
			<ArrowLeftIcon class="cn-rtl-flip size-4" />
			<span>{t.podcasts.backToList}</span>
		</a>
	{/if}

	{#if loading}
		<div class="flex flex-col gap-6">
			<div class="flex flex-col gap-5 border-b border-border pb-6 sm:flex-row">
				<Skeleton class="size-28 rounded-md sm:size-36" />
				<div class="flex flex-1 flex-col gap-3">
					<Skeleton class="h-4 w-32" />
					<Skeleton class="h-7 w-2/3" />
					<Skeleton class="h-4 w-48" />
					<div class="flex gap-2 pt-1">
						<Skeleton class="h-8 w-20" />
						<Skeleton class="h-8 w-24" />
					</div>
				</div>
			</div>
			<div class="flex flex-col gap-2">
				<Skeleton class="h-4 w-full max-w-2xl" />
				<Skeleton class="h-4 w-5/6 max-w-xl" />
				<Skeleton class="h-4 w-4/6 max-w-lg" />
			</div>
		</div>
	{:else if error && !episode}
		<p class="text-sm text-destructive">{error}</p>
	{:else if episode}
		<header class="flex flex-col gap-5 border-b border-border pb-6 sm:flex-row sm:items-start">
			{#if episode.image_url}
				<img
					src={episode.image_url}
					alt=""
					decoding="async"
					fetchpriority="high"
					class="size-28 shrink-0 rounded-md object-cover sm:size-36"
				/>
			{:else}
				<div class="size-28 shrink-0 rounded-md bg-secondary sm:size-36"></div>
			{/if}

			<div class="flex min-w-0 flex-1 flex-col gap-3">
				<div class="flex flex-col gap-1">
					{#if episode.podcast_title}
						<a
							href={withBase(`/podcasts/${episode.podcast_id}`)}
							class="w-fit text-sm text-muted-foreground hover:text-foreground"
						>
							{episode.podcast_title}
						</a>
					{/if}
					<h1 class="text-2xl font-semibold tracking-tight">{episode.title}</h1>
				</div>

				<div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
					{#if episode.published_at}
						<span class="tabular-nums">{formatDate(episode.published_at, i18n.locale)}</span>
					{/if}
					{#if episode.duration_seconds}
						<span class="font-mono tabular-nums">{formatDuration(episode.duration_seconds)}</span>
					{/if}
					{#if episode.season_number != null}
						<span class="tabular-nums">S{episode.season_number}</span>
					{/if}
					{#if episode.episode_number != null}
						<span class="tabular-nums">E{episode.episode_number}</span>
					{/if}
					{#if episode.file_size_bytes}
						<span class="font-mono tabular-nums">{formatBytes(episode.file_size_bytes)}</span>
					{/if}

					{#if episode.completed}
						<Badge variant="secondary">{t.episode.statusCompleted}</Badge>
					{:else if episode.duration_seconds && (episode.position_seconds ?? 0) > 0}
						<span class="font-mono tabular-nums">
							{i18n.locale === 'ja'
								? `${t.episode.remainingPrefix} ${formatDuration(Math.max(0, episode.duration_seconds - (episode.position_seconds ?? 0)))}`
								: `${formatDuration(Math.max(0, episode.duration_seconds - (episode.position_seconds ?? 0)))} ${t.episode.remainingPrefix}`}
						</span>
					{/if}
				</div>

				{#if (episode.persons?.length ?? 0) > 0}
					<div class="flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted-foreground">
						<span>{t.local.hosts}:</span>
						{#each episode.persons ?? [] as person (person.name + (person.href ?? ''))}
							<span class="inline-flex items-center gap-1">
								{#if person.href}
									<a
										href={person.href}
										target="_blank"
										rel="noopener noreferrer"
										class="text-foreground hover:underline"
									>
										{person.name}
									</a>
								{:else}
									<span class="text-foreground">{person.name}</span>
								{/if}
								{#if person.role}
									<span class="font-mono text-xs">{person.role}</span>
								{/if}
								<Button
									size="xs"
									variant={isPersonFollowed(person) ? 'ghost' : 'outline'}
									aria-pressed={isPersonFollowed(person)}
									onclick={() => void togglePersonFollow(person)}
								>
									{isPersonFollowed(person) ? t.hosts.following : t.hosts.follow}
								</Button>
							</span>
						{/each}
					</div>
				{/if}

				<div class="flex flex-wrap items-center gap-2 pt-1">
					<Button size="sm" onclick={handlePrimaryPlay}>
						{#if isCurrent && player.playing}
							<PauseIcon data-icon="inline-start" />
							{t.common.pause}
						{:else if !episode.completed && (episode.position_seconds ?? 0) > 0}
							<PlayIcon data-icon="inline-start" />
							{t.episode.resume}
						{:else}
							<PlayIcon data-icon="inline-start" />
							{t.common.play}
						{/if}
					</Button>
					<Button
						size="sm"
						variant={episode.completed ? 'secondary' : 'outline'}
						onclick={() => void toggleCompleted()}
					>
						<CheckIcon data-icon="inline-start" />
						{episode.completed ? t.episode.markUnplayed : t.episode.markCompleted}
					</Button>
					<Button size="sm" variant="outline" onclick={() => void enqueue('append')}>
						<ListPlusIcon data-icon="inline-start" />
						{t.home.addToQueue}
					</Button>
					<Button size="sm" variant="outline" onclick={() => void enqueue('play_next')}>
						<ListStartIcon data-icon="inline-start" />
						{t.home.playNext}
					</Button>
					<Button
						size="sm"
						variant={episode.is_favorited ? 'secondary' : 'outline'}
						onclick={() => void toggleFavorite()}
						aria-pressed={Boolean(episode.is_favorited)}
					>
						<HeartIcon data-icon="inline-start" class={episode.is_favorited ? 'fill-current' : ''} />
						{episode.is_favorited ? t.podcasts.unfavorite : t.podcasts.favorite}
					</Button>
					<PlaylistPicker episodeId={episode.id} />
					<ShareDialog episodeId={episode.id} />
					<Button size="sm" variant="outline" onclick={() => void openExternal()}>
						<ExternalLinkIcon data-icon="inline-start" />
						{t.episode.openExternal}
					</Button>
					{#if canManageLibrary}
						<EpisodeMetadataDialog episode={episode} onSaved={load} />
						<EpisodeChaptersDialog episodeId={episode.id} />
						<Button
							size="sm"
							variant="outline"
							disabled={processingBusy !== null}
							onclick={() => void detectAds()}
						>
							{processingLabels.detect}
						</Button>
						<Button
							size="sm"
							variant="outline"
							disabled={processingBusy !== null}
							onclick={() => void generateCut()}
						>
							{processingLabels.cut}
						</Button>
					{/if}
					<Button
						size="sm"
						variant={isEpisodeOffline(episode.id) ? 'secondary' : 'outline'}
						disabled={isEpisodeOfflineBusy(episode.id)}
						onclick={() => void toggleOfflineDownload()}
					>
						{#if isEpisodeOffline(episode.id)}
							<CheckIcon data-icon="inline-start" />
							{t.episode.savedOffline}
						{:else}
							<DownloadIcon data-icon="inline-start" />
							{t.episode.saveOffline}
						{/if}
					</Button>
					<Button size="sm" variant="ghost" onclick={() => void downloadEpisode()}>
						<DownloadIcon data-icon="inline-start" />
						{t.home.download}
					</Button>
				</div>
			</div>
		</header>

		{#if error}
			<p class="text-sm text-destructive">{error}</p>
		{/if}

		{#if downloadJob}
			<div class="flex max-w-3xl flex-col gap-1.5 rounded-lg border border-border bg-card px-3 py-2">
				<div class="flex items-center justify-between gap-3 text-xs">
					<span class="font-medium">
						{downloadJob.status === 'running'
							? downloadLabels.running
							: downloadJob.status === 'completed'
								? downloadLabels.completed
								: downloadJob.status === 'cancelled'
									? downloadLabels.cancelled
									: downloadLabels.failed}
					</span>
					{#if downloadJob.status === 'running' && downloadJob.total_bytes > 0}
						<span class="font-mono text-muted-foreground tabular-nums">
							{formatBytes(downloadJob.received_bytes)} / {formatBytes(downloadJob.total_bytes)}
						</span>
					{/if}
				</div>
				{#if downloadJob.status === 'running'}
					<div class="h-1.5 overflow-hidden rounded-full bg-secondary">
						<div
							class="h-full rounded-full bg-primary transition-all"
							style:width={downloadJob.total_bytes > 0
								? `${Math.min(100, Math.round((downloadJob.received_bytes / downloadJob.total_bytes) * 100))}%`
								: '30%'}
						></div>
					</div>
				{:else if downloadJob.error}
					<div class="flex flex-wrap items-center justify-between gap-2">
						<span class="text-xs text-destructive">{downloadJob.error}</span>
						<Button size="sm" variant="outline" onclick={() => void downloadEpisode()}>
							{downloadLabels.retry}
						</Button>
					</div>
				{/if}
			</div>
		{/if}

		{#if (episode.soundbites?.length ?? 0) > 0}
			<section class="flex max-w-3xl flex-col gap-2">
				<h2 class="text-sm font-medium text-muted-foreground">{t.local.soundbites}</h2>
				<div class="flex flex-wrap gap-1.5">
					{#each episode.soundbites ?? [] as bite, index (index)}
						<button
							type="button"
							onclick={() => episode && seekEpisodeTo(episode, bite.start_time)}
							title={t.episode.jumpToTimestamp}
							class="inline-flex items-center gap-1.5 rounded-md border border-border px-2 py-1 text-xs transition-colors hover:bg-muted"
						>
							<span class="font-mono text-primary tabular-nums">
								{formatDuration(bite.start_time)}
							</span>
							{#if bite.title}
								<span>{bite.title}</span>
							{/if}
						</button>
					{/each}
				</div>
			</section>
		{/if}

		<EpisodeBookmarksSection
			{episode}
			defaultPosition={() => (isCurrent ? Math.floor(player.position) : 0)}
		/>

		<section class="flex max-w-3xl flex-col gap-3">
			<h2 class="text-sm font-medium text-muted-foreground">{t.episode.showNotes}</h2>

			{#if !episode.description_plain?.trim()}
				<p class="text-sm text-muted-foreground">{t.episode.noShowNotes}</p>
			{:else}
				<div class="whitespace-pre-wrap break-words text-sm leading-7 text-foreground/90">
					{#each noteSegments as segment, index (index)}
						{#if segment.kind === 'url'}
							<a
								href={segment.value}
								target="_blank"
								rel="noopener noreferrer"
								class="underline decoration-border underline-offset-2 hover:text-foreground"
							>
								{segment.value}
							</a>
						{:else if segment.kind === 'timestamp'}
							<button
								type="button"
								onclick={() => episode && seekEpisodeTo(episode, segment.seconds)}
								title={t.episode.jumpToTimestamp}
								class="rounded px-1 font-mono text-xs text-primary tabular-nums underline decoration-primary/40 underline-offset-2 hover:bg-muted"
							>
								{segment.value}
							</button>
						{:else}
							{segment.value}
						{/if}
					{/each}
				</div>
			{/if}
		</section>

		<EpisodeSummarySection {episodeId} />
		<EpisodeTranscriptSection {episode} />
	{/if}
</div>
