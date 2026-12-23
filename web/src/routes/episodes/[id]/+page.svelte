<script lang="ts">
	import { onMount } from 'svelte';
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
		type Episode,
		type EpisodeBookmark,
		type EpisodeShare,
		type EpisodeTranscript,
		type PodcastPerson,
		type TranscriptResponse
	} from '$lib/api/client.svelte';
	import {
		followPerson,
		isPersonFollowed,
		loadPersonFollows,
		unfollowPersonKey
	} from '$lib/stores/personFollows.svelte';
	import { personKey } from '$lib/utils/persons';
	import { player, playEpisode, seekEpisodeTo, togglePlay } from '$lib/stores/player.svelte';
	import {
		canUseOfflineStorage,
		downloadEpisodeOffline,
		isEpisodeOffline,
		isEpisodeOfflineBusy,
		removeOfflineEpisode
	} from '$lib/offline/downloads.svelte';
	import { onSync } from '$lib/realtime.svelte';
	import { formatBytes, formatDate, formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import { tokenizeShowNotes } from '$lib/utils/show-notes';
	import PlaylistPicker from '$lib/components/PlaylistPicker.svelte';
	import ShareDialog from '$lib/components/ShareDialog.svelte';
	import EpisodeMetadataDialog from '$lib/components/EpisodeMetadataDialog.svelte';
	import EpisodeChaptersDialog from '$lib/components/EpisodeChaptersDialog.svelte';
	import BookmarkDialog from '$lib/components/BookmarkDialog.svelte';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';
	import ListStartIcon from '@lucide/svelte/icons/list-start';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import HeartIcon from '@lucide/svelte/icons/heart';
	import CheckIcon from '@lucide/svelte/icons/check';
	import FileTextIcon from '@lucide/svelte/icons/file-text';
	import BookmarkPlusIcon from '@lucide/svelte/icons/bookmark-plus';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import Share2Icon from '@lucide/svelte/icons/share-2';
	import { Textarea } from '$lib/components/ui/textarea';

	const t = $derived(messages());
	const episodeId = $derived(Number(page.params.id));

	let episode = $state<Episode | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let transcript = $state<EpisodeTranscript | null>(null);
	let transcriptLoading = $state(false);
	let transcriptError = $state<string | null>(null);
	let transcribing = $state(false);
	let bookmarks = $state<EpisodeBookmark[]>([]);
	let bookmarksLoading = $state(false);
	let bookmarkDialogOpen = $state(false);
	let bookmarkDefaultPosition = $state(0);
	let editingBookmarkId = $state<number | null>(null);
	let editingNote = $state('');
	let bookmarkBusy = $state<number | null>(null);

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
		transcript = null;
		transcriptError = null;
		bookmarks = [];
		editingBookmarkId = null;
		try {
			episode = await apiRequest<Episode>(`/api/v1/episodes/${episodeId}`);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			loading = false;
		}
		if (episode) {
			void loadTranscript();
			void loadBookmarks(episodeId);
		}
	}

	async function loadBookmarks(id: number) {
		if (!authStore.token || !Number.isFinite(id)) return;
		bookmarksLoading = true;
		try {
			bookmarks = await apiRequest<EpisodeBookmark[]>(`/api/v1/episodes/${id}/bookmarks`);
		} catch {
			bookmarks = [];
		} finally {
			bookmarksLoading = false;
		}
	}

	function openAddBookmark() {
		bookmarkDefaultPosition = isCurrent ? Math.floor(player.position) : 0;
		bookmarkDialogOpen = true;
	}

	function startEditBookmark(bookmark: EpisodeBookmark) {
		editingBookmarkId = bookmark.id;
		editingNote = bookmark.note ?? '';
	}

	async function saveBookmarkNote(bookmark: EpisodeBookmark) {
		if (bookmarkBusy) return;
		bookmarkBusy = bookmark.id;
		try {
			const updated = await apiRequest<EpisodeBookmark>(
				`/api/v1/episodes/${episodeId}/bookmarks/${bookmark.id}`,
				{ method: 'PATCH', body: JSON.stringify({ note: editingNote }) }
			);
			bookmarks = bookmarks.map((item) => (item.id === updated.id ? updated : item));
			editingBookmarkId = null;
			toast(t.bookmarks.updated);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			bookmarkBusy = null;
		}
	}

	async function shareBookmark(bookmark: EpisodeBookmark) {
		if (bookmarkBusy) return;
		bookmarkBusy = bookmark.id;
		try {
			const share = await apiRequest<EpisodeShare>(`/api/v1/episodes/${episodeId}/shares`, {
				method: 'POST',
				body: JSON.stringify({})
			});
			const url = `${window.location.origin}${withBase(share.share_path)}?t=${bookmark.position_seconds}`;
			await navigator.clipboard.writeText(url);
			toast(t.share.copied);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			bookmarkBusy = null;
		}
	}

	async function deleteBookmark(bookmark: EpisodeBookmark) {
		if (bookmarkBusy) return;
		bookmarkBusy = bookmark.id;
		try {
			await apiRequest(`/api/v1/episodes/${episodeId}/bookmarks/${bookmark.id}`, {
				method: 'DELETE'
			});
			bookmarks = bookmarks.filter((item) => item.id !== bookmark.id);
			if (editingBookmarkId === bookmark.id) editingBookmarkId = null;
			toast(t.bookmarks.deleted);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			bookmarkBusy = null;
		}
	}

	async function loadTranscript() {
		if (!episode) return;
		const currentEpisodeId = episode.id;
		transcriptLoading = true;
		transcriptError = null;
		try {
			const res = await apiRequest<TranscriptResponse>(
				`/api/v1/episodes/${currentEpisodeId}/transcript`
			);
			if (episode?.id === currentEpisodeId) transcript = res.transcript;
		} catch (err) {
			transcriptError =
				err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			transcriptLoading = false;
		}
	}

	async function transcribeEpisode() {
		if (!episode) return;
		const currentEpisodeId = episode.id;
		transcribing = true;
		transcriptError = null;
		try {
			const res = await apiRequest<TranscriptResponse>(
				`/api/v1/episodes/${currentEpisodeId}/transcribe`,
				{ method: 'POST' }
			);
			if (episode?.id === currentEpisodeId) transcript = res.transcript;
			toast(t.episode.transcriptReadyToast);
		} catch (err) {
			const message =
				err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			transcriptError = message;
			toast.error(message);
		} finally {
			transcribing = false;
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

	async function downloadEpisode() {
		if (!episode) return;
		error = null;
		try {
			await apiRequest(`/api/v1/episodes/${episode.id}/download`, { method: 'POST' });
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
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
		void loadPersonFollows();
		void load().then(() => {
			const tParam = page.url.searchParams.get('t');
			if (!episode || tParam === null) return;
			const seconds = Number(tParam);
			if (Number.isFinite(seconds) && seconds >= 0) {
				seekEpisodeTo(episode, seconds);
			}
		});
		return onSync((kind) => {
			if (kind === 'bookmarks') void loadBookmarks(episodeId);
		});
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
					{#if canManageLibrary}
						<EpisodeMetadataDialog episode={episode} onSaved={load} />
						<EpisodeChaptersDialog episodeId={episode.id} />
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

		<section class="flex max-w-3xl flex-col gap-3">
			<div class="flex flex-wrap items-center justify-between gap-2">
				<h2 class="text-sm font-medium text-muted-foreground">{t.bookmarks.title}</h2>
				<Button size="sm" variant="outline" onclick={openAddBookmark}>
					<BookmarkPlusIcon data-icon="inline-start" />
					{t.bookmarks.add}
				</Button>
			</div>
			{#if bookmarksLoading}
				<p class="text-sm text-muted-foreground">{t.common.loading}</p>
			{:else if bookmarks.length === 0}
				<p class="text-sm text-muted-foreground">{t.bookmarks.empty}</p>
			{:else}
				<ul class="divide-y divide-border border-y border-border">
					{#each bookmarks as bookmark (bookmark.id)}
						<li class="flex flex-col gap-2 py-3">
							<div class="flex items-start gap-3">
								<button
									type="button"
									onclick={() => episode && seekEpisodeTo(episode, bookmark.position_seconds)}
									title={t.bookmarks.playFrom}
									class="shrink-0 rounded px-1 font-mono text-xs text-primary tabular-nums underline decoration-primary/40 underline-offset-2 hover:bg-muted"
								>
									{formatDuration(bookmark.position_seconds)}
								</button>
								{#if editingBookmarkId === bookmark.id}
									<div class="flex min-w-0 flex-1 flex-col gap-2">
										<Textarea rows={2} bind:value={editingNote} placeholder={t.bookmarks.notePlaceholder} />
										<div class="flex gap-2">
											<Button
												size="xs"
												disabled={bookmarkBusy === bookmark.id}
												onclick={() => void saveBookmarkNote(bookmark)}
											>
												{t.common.save}
											</Button>
											<Button
												size="xs"
												variant="ghost"
												onclick={() => (editingBookmarkId = null)}
											>
												{t.common.cancel}
											</Button>
										</div>
									</div>
								{:else}
									<div class="flex min-w-0 flex-1 flex-col">
										{#if bookmark.note}
											<p class="whitespace-pre-wrap break-words text-sm leading-6 text-foreground/90">
												{bookmark.note}
											</p>
										{:else}
											<p class="text-sm text-muted-foreground">—</p>
										{/if}
									</div>
									<div class="flex shrink-0 items-center gap-1">
										<Button
											size="icon-xs"
											variant="ghost"
											disabled={bookmarkBusy === bookmark.id}
											onclick={() => void shareBookmark(bookmark)}
											aria-label={t.share.button}
											title={t.share.button}
										>
											<Share2Icon />
										</Button>
										<Button
											size="icon-xs"
											variant="ghost"
											onclick={() => startEditBookmark(bookmark)}
											aria-label={t.bookmarks.edit}
											title={t.bookmarks.edit}
										>
											<PencilIcon />
										</Button>
										<Button
											size="icon-xs"
											variant="ghost"
											disabled={bookmarkBusy === bookmark.id}
											onclick={() => void deleteBookmark(bookmark)}
											aria-label={t.common.delete}
											title={t.common.delete}
										>
											<Trash2Icon />
										</Button>
									</div>
								{/if}
							</div>
						</li>
					{/each}
				</ul>
			{/if}
		</section>

		<BookmarkDialog
			bind:open={bookmarkDialogOpen}
			episodeId={episodeId}
			defaultPosition={bookmarkDefaultPosition}
			onSaved={() => void loadBookmarks(episodeId)}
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

		<section class="flex max-w-3xl flex-col gap-3">
			<div class="flex flex-wrap items-center justify-between gap-2">
				<h2 class="text-sm font-medium text-muted-foreground">{t.episode.transcript}</h2>
				<Button
					size="sm"
					variant="outline"
					disabled={transcribing}
					onclick={() => void transcribeEpisode()}
				>
					<FileTextIcon data-icon="inline-start" />
					{transcribing ? t.episode.transcribing : t.episode.transcribe}
				</Button>
			</div>

			{#if transcriptLoading}
				<div class="flex flex-col gap-2">
					<Skeleton class="h-4 w-full" />
					<Skeleton class="h-4 w-5/6" />
					<Skeleton class="h-4 w-2/3" />
				</div>
			{:else if transcriptError}
				<p class="text-sm text-destructive">{transcriptError}</p>
			{:else if transcript && transcript.segments.length > 0}
				<div class="flex flex-col divide-y divide-border border-y border-border">
					{#each transcript.segments as segment, index (index)}
						<div class="flex items-start gap-3 py-3 [content-visibility:auto] [contain-intrinsic-size:auto_3.5rem]">
							<button
								type="button"
								onclick={() => episode && seekEpisodeTo(episode, segment.start_time)}
								title={t.episode.jumpToTimestamp}
								class="shrink-0 rounded px-1 font-mono text-xs text-primary tabular-nums underline decoration-primary/40 underline-offset-2 hover:bg-muted"
							>
								{formatDuration(segment.start_time)}
							</button>
							<p class="whitespace-pre-wrap break-words text-sm leading-6 text-foreground/90">
								{segment.text}
							</p>
						</div>
					{/each}
				</div>
			{:else if transcript}
				<p class="whitespace-pre-wrap break-words text-sm leading-7 text-foreground/90">
					{transcript.content}
				</p>
			{:else}
				<p class="text-sm text-muted-foreground">{t.episode.noTranscript}</p>
			{/if}
		</section>
	{/if}
</div>
