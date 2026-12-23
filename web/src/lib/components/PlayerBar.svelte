<script lang="ts">
	import * as Popover from '$lib/components/ui/popover';
	import * as Sheet from '$lib/components/ui/sheet';
	import * as Tabs from '$lib/components/ui/tabs';
	import { toast } from 'svelte-sonner';
	import { Badge } from '$lib/components/ui/badge';
	import { Button } from '$lib/components/ui/button';
	import { Separator } from '$lib/components/ui/separator';
	import { Slider } from '$lib/components/ui/slider';
	import { messages } from '$lib/i18n/index.svelte';
	import {
		apiRequest,
		authStore,
		type Episode,
		type EpisodeBookmark,
		type QueueItemView,
		type QueueResponse
	} from '$lib/api/client.svelte';
	import {
		PLAYBACK_SPEEDS,
		clearSleepTimer,
		playEpisode,
		playNextInQueue,
		player,
		seekEpisodeTo,
		seekTo,
		setSleepEndOfEpisode,
		setSleepTimerMinutes,
		setSpeed,
		setVolume,
		skipBy,
		toggleAutoPlay,
		toggleMute,
		togglePlay,
		toggleShowRemaining,
		toggleVoiceBoost
	} from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import { tokenizeShowNotes } from '$lib/utils/show-notes';
	import { onSync } from '$lib/realtime.svelte';
	import { bookmarkQuickAdd, consumeQuickBookmark } from '$lib/stores/bookmarkQuickAdd.svelte';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';
	import RotateCwIcon from '@lucide/svelte/icons/rotate-cw';
	import SkipForwardIcon from '@lucide/svelte/icons/skip-forward';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import Volume2Icon from '@lucide/svelte/icons/volume-2';
	import VolumeXIcon from '@lucide/svelte/icons/volume-x';
	import ChevronUpIcon from '@lucide/svelte/icons/chevron-up';
	import ChevronDownIcon from '@lucide/svelte/icons/chevron-down';
	import BookmarkPlusIcon from '@lucide/svelte/icons/bookmark-plus';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
	import BookmarkDialog from '$lib/components/BookmarkDialog.svelte';
	import MarqueeText from '$lib/components/MarqueeText.svelte';
	import HardDriveIcon from '@lucide/svelte/icons/hard-drive';
	import CastIcon from '@lucide/svelte/icons/cast';
	import { castAvailable, castState, startCast, stopCast } from '$lib/cast.svelte';

	const t = $derived(messages());
	const shortcutHints = $derived(
		t.player.shortcutsHint
			.split(/[、,]/)
			.map((part) => part.trim())
			.filter(Boolean)
			.map((part) => {
				const match = part.match(/^([A-Za-z←→[\]-]+(?:\s*\/\s*[A-Za-z←→[\]-]+)*)\s+(.+)$/);
				if (!match) return { keys: [] as string[], label: part };
				const keys = match[1]
					.replace(/\s*\/\s*/g, '/')
					.split('/')
					.map((k) => k.trim())
					.filter(Boolean);
				return { keys, label: match[2].trim() };
			})
	);
	const canCast = castAvailable();
	const SLEEP_PRESETS = [15, 30, 45, 60];

	let sheetOpen = $state(false);
	let queueItems = $state<QueueItemView[]>([]);
	let queueLoading = $state(false);
	let activeSheetTab = $state('queue');
	let notesCache = $state<Record<number, string>>({});
	let notesLoading = $state(false);
	let scrubbing = $state(false);
	let scrubPosition = $state(0);
	let bookmarkDialogOpen = $state(false);
	let bookmarkPosition = $state(0);
	let bookmarks = $state<EpisodeBookmark[]>([]);
	let bookmarksLoading = $state(false);

	const displayedPosition = $derived(scrubbing ? scrubPosition : player.position);

	function handleSeekStart() {
		scrubbing = true;
		scrubPosition = player.position;
	}

	function handleSeekChange(value: number) {
		if (!scrubbing) return;
		scrubPosition = value;
	}

	function handleSeekCommit(value: number) {
		scrubbing = false;
		seekTo(value);
	}

	const remainingSeconds = $derived(Math.max(0, player.duration - player.position));
	const displaySecondary = $derived(
		player.showRemaining
			? `-${formatDuration(remainingSeconds)}`
			: formatDuration(player.duration)
	);
	const sleepBadge = $derived(
		player.sleepMode === 'duration'
			? formatDuration(player.sleepRemainingSeconds)
			: player.sleepMode === 'end_of_episode'
				? 'END'
				: null
	);
	const activeChapterIndex = $derived.by(() => {
		if (player.chapters.length === 0) return -1;
		let currentIdx = -1;
		for (let i = 0; i < player.chapters.length; i += 1) {
			if (player.chapters[i].start_time <= player.position + 0.5) {
				currentIdx = i;
			} else {
				break;
			}
		}
		return currentIdx;
	});
	const activeNotesText = $derived(player.current ? (notesCache[player.current.id] ?? '') : '');
	const noteSegments = $derived(tokenizeShowNotes(activeNotesText));
	const chapterDots = $derived.by(() => {
		if (player.duration <= 0 || player.chapters.length === 0) return [];
		return player.chapters
			.map((ch) => ({
				pct: Math.max(0, Math.min(100, (ch.start_time / player.duration) * 100)),
				title: ch.title,
				start: ch.start_time
			}))
			.filter((dot) => dot.pct > 0.5 && dot.pct < 99.5);
	});
	const bookmarkDots = $derived.by(() => {
		if (player.duration <= 0 || bookmarks.length === 0) return [];
		return bookmarks
			.map((bookmark) => ({
				pct: Math.max(0, Math.min(100, (bookmark.position_seconds / player.duration) * 100)),
				time: bookmark.position_seconds,
				note: bookmark.note
			}))
			.filter((dot) => dot.pct >= 0 && dot.pct <= 100);
	});

	async function loadQueuePreview() {
		if (!authStore.token) {
			queueItems = [];
			return;
		}
		queueLoading = true;
		try {
			const res = await apiRequest<QueueResponse>('/api/v1/queue');
			queueItems = res.items;
		} catch {
			queueItems = [];
		} finally {
			queueLoading = false;
		}
	}

	async function loadNotesForCurrent() {
		const currentId = player.current?.id;
		if (!currentId || !authStore.token || currentId in notesCache) return;
		notesLoading = true;
		try {
			const detail = await apiRequest<Episode>(`/api/v1/episodes/${currentId}`);
			notesCache = { ...notesCache, [currentId]: detail.description_plain ?? '' };
		} catch {
			notesCache = { ...notesCache, [currentId]: '' };
		} finally {
			notesLoading = false;
		}
	}

	async function moveQueueItem(index: number, delta: number) {
		const target = index + delta;
		if (target < 0 || target >= queueItems.length) return;
		const next = [...queueItems];
		const [moved] = next.splice(index, 1);
		next.splice(target, 0, moved);
		queueItems = next;
		try {
			await apiRequest('/api/v1/queue/reorder', {
				method: 'PUT',
				body: JSON.stringify({ episode_ids: next.map((item) => item.episode.id) })
			});
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
			void loadQueuePreview();
		}
	}

	async function removeQueueItem(item: QueueItemView) {
		try {
			await apiRequest(`/api/v1/queue/${item.episode.id}`, { method: 'DELETE' });
			queueItems = queueItems.filter((entry) => entry.id !== item.id);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}

	function openBookmarkDialog() {
		if (!player.current) return;
		bookmarkPosition = Math.floor(player.position);
		bookmarkDialogOpen = true;
	}

	async function loadBookmarksForCurrent() {
		const currentId = player.current?.id;
		if (!currentId || !authStore.token) {
			bookmarks = [];
			return;
		}
		bookmarksLoading = true;
		try {
			const list = await apiRequest<EpisodeBookmark[]>(`/api/v1/episodes/${currentId}/bookmarks`);
			if (player.current?.id === currentId) bookmarks = list;
		} catch {
			if (player.current?.id === currentId) bookmarks = [];
		} finally {
			if (player.current?.id === currentId) bookmarksLoading = false;
		}
	}

	async function deleteBookmark(bookmark: EpisodeBookmark) {
		try {
			await apiRequest(`/api/v1/episodes/${bookmark.episode_id}/bookmarks/${bookmark.id}`, {
				method: 'DELETE'
			});
			bookmarks = bookmarks.filter((item) => item.id !== bookmark.id);
			toast(t.bookmarks.deleted);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}

	function playFromBookmark(bookmark: EpisodeBookmark) {
		if (!player.current) return;
		seekEpisodeTo(player.current, bookmark.position_seconds);
	}

	$effect(() => {
		if (sheetOpen && activeSheetTab === 'bookmarks') {
			void loadBookmarksForCurrent();
		}
	});

	$effect(() => {
		if (player.current?.id) {
			void loadBookmarksForCurrent();
		} else {
			bookmarks = [];
		}
	});

	$effect(() => {
		if (bookmarkQuickAdd.pending && player.current) {
			consumeQuickBookmark();
			openBookmarkDialog();
		}
	});

	$effect(() => {
		return onSync((kind) => {
			if (kind === 'bookmarks') {
				void loadBookmarksForCurrent();
			} else if (kind === 'queue' && sheetOpen && activeSheetTab === 'queue') {
				void loadQueuePreview();
			}
		});
	});

	function handleSheetOpenChange(next: boolean) {
		sheetOpen = next;
		if (next) {
			void loadQueuePreview();
			if (activeSheetTab === 'notes') {
				void loadNotesForCurrent();
			}
		}
	}

	function handleSheetTabChange(next: string) {
		activeSheetTab = next;
		if (next === 'notes') {
			void loadNotesForCurrent();
		} else if (next === 'queue') {
			void loadQueuePreview();
		}
	}

	async function handleCastToggle() {
		if (!player.current) return;
		if (player.casting) {
			stopCast();
			return;
		}
		const ok = await startCast(player.current);
		if (!ok) toast.error(t.player.castFailed);
	}
</script>

{#if player.current}
<footer class="fixed inset-x-0 bottom-0 bg-background">
	<Separator />

	{#if player.current}
		<div class="mx-auto w-full max-w-6xl px-4 pt-1 sm:px-6 md:hidden">
			<Slider
				type="single"
				value={displayedPosition}
				min={0}
				max={Math.max(player.duration, 1)}
				onValueChange={handleSeekChange}
				onValueCommit={handleSeekCommit}
				aria-label="Seek"
				onpointerdown={handleSeekStart}
			/>
		</div>
	{/if}

	<div class="mx-auto flex h-16 max-w-6xl items-center justify-between gap-3 px-4 sm:px-6">
		<!-- Left: artwork + title + time -->
		<div class="flex min-w-0 flex-1 items-center gap-3">
			{#if player.current}
				<button
					type="button"
					onclick={() => handleSheetOpenChange(true)}
					class="shrink-0 hover:opacity-85"
					aria-label={t.player.expand}
				>
					{#if player.current.image_url}
						<img
							src={player.current.image_url}
							alt=""
							decoding="async"
							class="size-10 rounded object-cover"
						/>
					{:else}
						<div class="size-10 rounded bg-secondary"></div>
					{/if}
				</button>

				<div class="flex min-w-0 flex-col">
					<button
						type="button"
						onclick={() => handleSheetOpenChange(true)}
						class="truncate text-start text-sm font-medium hover:underline"
					>
						{player.current.title}
					</button>
					<div class="flex items-center gap-2 text-xs text-muted-foreground">
						{#if player.current.podcast_title}
							<span class="hidden truncate sm:inline">{player.current.podcast_title}</span>
							<span class="hidden sm:inline" aria-hidden="true">·</span>
						{/if}
						<button
							type="button"
							onclick={toggleShowRemaining}
							class="shrink-0 font-mono tabular-nums hover:text-foreground"
						>
							{formatDuration(player.position)} / {displaySecondary}
						</button>
						{#if player.playingFromOffline}
							<HardDriveIcon class="size-3 shrink-0" aria-label={t.player.offlineSource} />
						{/if}
					</div>
				</div>
			{:else}
				<span class="text-sm text-muted-foreground">{t.player.ready}</span>
			{/if}
		</div>

		{#if player.current}
			<!-- Center: transport + desktop seek -->
			<div class="flex shrink-0 items-center gap-1 md:gap-2">
				<Button variant="ghost" size="icon-sm" onclick={() => skipBy(-15)} aria-label="-15s">
					<RotateCcwIcon />
				</Button>
				<Button
					variant="default"
					size="icon"
					onclick={togglePlay}
					aria-label={player.playing ? t.common.pause : t.common.play}
				>
					{#if player.playing}
						<PauseIcon />
					{:else}
						<PlayIcon />
					{/if}
				</Button>
				<Button variant="ghost" size="icon-sm" onclick={() => skipBy(30)} aria-label="+30s">
					<RotateCwIcon />
				</Button>
				<Button
					variant="ghost"
					size="icon-sm"
					onclick={() => void playNextInQueue()}
					aria-label={t.player.nextInQueue}
					class="hidden sm:inline-flex"
				>
					<SkipForwardIcon />
				</Button>

				<div class="relative ms-2 hidden w-40 items-center lg:flex">
					<Slider
						type="single"
						value={displayedPosition}
						min={0}
						max={Math.max(player.duration, 1)}
						onValueChange={handleSeekChange}
						onValueCommit={handleSeekCommit}
						aria-label="Seek"
						onpointerdown={handleSeekStart}
					/>
					{#each chapterDots as dot, i (i)}
						<span
							class="pointer-events-none absolute top-1/2 size-1 -translate-x-1/2 -translate-y-1/2 rounded-full bg-background/80"
							style="left: {dot.pct}%"
							title={dot.title}
							aria-hidden="true"
						></span>
					{/each}
					{#each bookmarkDots as dot, i (i)}
						<span
							class="pointer-events-none absolute top-1/2 size-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-primary"
							style="left: {dot.pct}%"
							title={`${formatDuration(dot.time)}${dot.note ? ` · ${dot.note}` : ''}`}
							aria-hidden="true"
						></span>
					{/each}
				</div>
			</div>

			<!-- Right: bookmark, cast, speed, sleep timer, volume, expand -->
			<div class="flex shrink-0 items-center gap-1">
				<Button
					variant="ghost"
					size="icon-sm"
					onclick={openBookmarkDialog}
					aria-label={t.bookmarks.add}
					title={t.bookmarks.add}
				>
					<BookmarkPlusIcon />
				</Button>
				{#if canCast}
					<Button
						variant={player.casting ? 'secondary' : 'ghost'}
						size={player.casting ? 'sm' : 'icon-sm'}
						disabled={castState.loading}
						onclick={() => void handleCastToggle()}
						aria-label={player.casting ? t.player.castStop : t.player.cast}
						title={player.casting ? t.player.castStop : t.player.cast}
					>
						<CastIcon data-icon={player.casting ? 'inline-start' : undefined} />
						{#if player.casting}
							<span class="hidden text-xs sm:inline">{t.player.casting}</span>
						{/if}
					</Button>
				{/if}
				<Popover.Root>
					<Popover.Trigger>
						{#snippet child({ props })}
							<Button
								{...props}
								variant="outline"
								size="sm"
								class="hidden font-mono tabular-nums sm:inline-flex"
								aria-label={t.player.speed}
							>
								{player.speed}x
							</Button>
						{/snippet}
					</Popover.Trigger>
					<Popover.Content align="end" class="w-60 p-3">
						<div class="flex flex-col gap-3">
							<div class="flex items-center justify-between text-xs">
								<span class="text-muted-foreground">{t.player.speed}</span>
								<span class="font-mono font-medium tabular-nums">
									{player.speed.toFixed(2).replace(/\.00$/, '').replace(/(\.\d)0$/, '$1')}x
								</span>
							</div>
							<Slider
								type="single"
								value={player.speed}
								min={0.5}
								max={3}
								step={0.05}
								onValueChange={(value) => setSpeed(value)}
								aria-label={t.player.speed}
							/>
							<div class="grid grid-cols-3 gap-1">
								{#each PLAYBACK_SPEEDS as rate (rate)}
									<Button
										size="xs"
										variant={Math.abs(player.speed - rate) < 0.01 ? 'default' : 'ghost'}
										class="font-mono tabular-nums"
										onclick={() => setSpeed(rate)}
									>
										{rate}x
									</Button>
								{/each}
							</div>
						</div>
					</Popover.Content>
				</Popover.Root>

				<Popover.Root>
					<Popover.Trigger>
						{#snippet child({ props })}
							<Button
								{...props}
								variant={sleepBadge ? 'secondary' : 'ghost'}
								size={sleepBadge ? 'sm' : 'icon-sm'}
								class="hidden sm:inline-flex"
								aria-label={t.player.sleepTimer}
							>
								<MoonIcon data-icon={sleepBadge ? 'inline-start' : undefined} />
								{#if sleepBadge}
									<span class="font-mono text-xs tabular-nums">{sleepBadge}</span>
								{/if}
							</Button>
						{/snippet}
					</Popover.Trigger>
					<Popover.Content align="end" class="w-52 p-2">
						<div class="flex flex-col gap-1">
							<p class="px-2 py-1 text-xs text-muted-foreground">{t.player.sleepTimer}</p>
							<Button
								size="sm"
								variant={player.sleepMode === 'off' ? 'secondary' : 'ghost'}
								class="justify-start"
								onclick={clearSleepTimer}
							>
								{t.player.sleepOff}
							</Button>
							{#each SLEEP_PRESETS as mins (mins)}
								<Button
									size="sm"
									variant="ghost"
									class="justify-start font-mono tabular-nums"
									onclick={() => setSleepTimerMinutes(mins)}
								>
									{mins}{t.common.minutes}
								</Button>
							{/each}
							<Button
								size="sm"
								variant={player.sleepMode === 'end_of_episode' ? 'secondary' : 'ghost'}
								class="justify-start"
								onclick={setSleepEndOfEpisode}
							>
								{t.player.sleepEndOfEpisode}
							</Button>
						</div>
					</Popover.Content>
				</Popover.Root>

				<Popover.Root>
					<Popover.Trigger>
						{#snippet child({ props })}
							<Button
								{...props}
								variant="ghost"
								size="icon-sm"
								class="hidden md:inline-flex"
								aria-label={t.player.volume}
							>
								{#if player.muted || player.volume === 0}
									<VolumeXIcon />
								{:else}
									<Volume2Icon />
								{/if}
							</Button>
						{/snippet}
					</Popover.Trigger>
					<Popover.Content align="end" class="w-48 p-3">
						<div class="flex items-center gap-2">
							<Button variant="ghost" size="icon-xs" onclick={toggleMute} aria-label={t.player.mute}>
								{#if player.muted || player.volume === 0}
									<VolumeXIcon />
								{:else}
									<Volume2Icon />
								{/if}
							</Button>
							<Slider
								type="single"
								class="flex-1"
								value={player.muted ? 0 : player.volume}
								min={0}
								max={1}
								step={0.05}
								onValueChange={(value) => setVolume(value)}
								aria-label={t.player.volume}
							/>
						</div>
					</Popover.Content>
				</Popover.Root>

				<Button
					variant="ghost"
					size="icon-sm"
					onclick={() => handleSheetOpenChange(true)}
					aria-label={t.player.expand}
				>
					<ChevronUpIcon />
				</Button>
			</div>
		{/if}
	</div>
</footer>
{/if}

<Sheet.Root open={sheetOpen} onOpenChange={handleSheetOpenChange}>
	<Sheet.Content
		side="bottom"
		showCloseButton={false}
		class="inset-0 h-dvh w-screen max-w-none flex flex-col gap-0 overflow-hidden rounded-none border-0 p-0"
	>
		<div class="flex h-full w-full flex-col overflow-y-auto bg-background lg:overflow-hidden">
			<div class="mx-auto flex h-14 w-full max-w-6xl shrink-0 items-center justify-between px-4 sm:px-6">
				<Button
					variant="ghost"
					size="icon-sm"
					onclick={() => (sheetOpen = false)}
					aria-label={t.common.cancel}
				>
					<ChevronDownIcon />
				</Button>
				<Sheet.Title class="text-xs font-medium text-foreground/75">
					{t.player.nowPlaying}
				</Sheet.Title>
				<Sheet.Description class="sr-only">{t.player.nowPlaying}</Sheet.Description>
				<div class="flex min-w-8 items-center justify-end">
					{#if player.playingFromOffline}
						<Badge variant="secondary">
							<HardDriveIcon data-icon="inline-start" />
							{t.player.offlineSource}
						</Badge>
					{/if}
				</div>
			</div>

			{#if player.current}
				<div class="mx-auto grid w-full max-w-5xl flex-1 grid-cols-1 gap-8 px-6 py-4 lg:grid-cols-12 lg:items-center lg:gap-14 lg:py-6">
					<!-- Left: Artwork + Title + Transport -->
					<div class="flex flex-col items-center gap-4 lg:col-span-6 lg:gap-5">
						{#if player.current.image_url}
							<img
								src={player.current.image_url}
								alt=""
								loading="lazy"
								decoding="async"
								class="size-[min(16rem,36dvh)] rounded-2xl object-cover shadow-md ring-1 ring-border/70 sm:size-[min(18rem,38dvh)] lg:size-[min(20rem,38dvh)]"
							/>
						{:else}
							<div class="size-[min(16rem,36dvh)] rounded-2xl bg-secondary shadow-md ring-1 ring-border/70 sm:size-[min(18rem,38dvh)] lg:size-[min(20rem,38dvh)]"></div>
						{/if}

						<div class="flex w-full max-w-md flex-col items-center gap-1.5 text-center">
							<MarqueeText text={player.current.title} class="text-center">
								<a
									href={withBase(`/episodes/${player.current.id}`)}
									onclick={() => (sheetOpen = false)}
									class="text-xl leading-snug font-semibold tracking-tight hover:underline sm:text-2xl"
								>
									{player.current.title}
								</a>
							</MarqueeText>
							{#if player.current.podcast_title}
								<MarqueeText text={player.current.podcast_title} class="text-center">
									<a
										href={withBase(`/podcasts/${player.current.podcast_id}`)}
										onclick={() => (sheetOpen = false)}
										class="text-sm text-foreground/75 hover:text-foreground"
									>
										{player.current.podcast_title}
									</a>
								</MarqueeText>
							{/if}
							{#if activeChapterIndex >= 0}
								<span class="mt-0.5 max-w-full truncate text-xs text-muted-foreground">
									{player.chapters[activeChapterIndex].title}
								</span>
							{/if}
						</div>

						<div class="flex w-full max-w-md flex-col gap-2">
							<div class="relative flex items-center">
								<Slider
									type="single"
									value={displayedPosition}
									min={0}
									max={Math.max(player.duration, 1)}
									onValueChange={handleSeekChange}
									onValueCommit={handleSeekCommit}
									aria-label="Seek"
									onpointerdown={handleSeekStart}
								/>
								{#each chapterDots as dot, i (i)}
									<button
										type="button"
										class="absolute top-1/2 size-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-background/90 ring-1 ring-border"
										style="left: {dot.pct}%"
										title={dot.title}
										onclick={() => seekTo(dot.start)}
										aria-label={dot.title}
									></button>
								{/each}
								{#each bookmarkDots as dot, i (i)}
									<button
										type="button"
										class="absolute top-1/2 size-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-primary ring-1 ring-background"
										style="left: {dot.pct}%"
										title={formatDuration(dot.time)}
										onclick={() => seekTo(dot.time)}
										aria-label={`${t.bookmarks.playFrom} ${formatDuration(dot.time)}`}
									></button>
								{/each}
							</div>
							<div class="flex items-center justify-between font-mono text-xs text-muted-foreground tabular-nums">
								<span>{formatDuration(displayedPosition)}</span>
								<button type="button" onclick={toggleShowRemaining} class="hover:text-foreground">
									{displaySecondary}
								</button>
							</div>
						</div>

						<div class="flex items-center justify-center gap-3">
							<Button
								variant="ghost"
								size="icon-lg"
								class="rounded-full"
								onclick={() => skipBy(-player.skipBackSeconds)}
								aria-label={`-${player.skipBackSeconds}s`}
							>
								<RotateCcwIcon />
							</Button>
							<Button
								variant="default"
								size="icon-lg"
								class="size-14 rounded-full shadow-sm"
								onclick={togglePlay}
								aria-label={player.playing ? t.common.pause : t.common.play}
							>
								{#if player.playing}
									<PauseIcon />
								{:else}
									<PlayIcon />
								{/if}
							</Button>
							<Button
								variant="ghost"
								size="icon-lg"
								class="rounded-full"
								onclick={() => skipBy(player.skipForwardSeconds)}
								aria-label={`+${player.skipForwardSeconds}s`}
							>
								<RotateCwIcon />
							</Button>
							<Button
								variant="ghost"
								size="icon-lg"
								class="rounded-full"
								onclick={() => void playNextInQueue()}
								aria-label={t.player.nextInQueue}
							>
								<SkipForwardIcon />
							</Button>
						</div>

						<div class="flex w-full max-w-md flex-wrap items-center justify-center gap-1.5">
							<Popover.Root>
								<Popover.Trigger>
									{#snippet child({ props })}
										<Button {...props} variant="ghost" size="sm" class="font-mono tabular-nums text-muted-foreground hover:text-foreground">
											{player.speed}x
										</Button>
									{/snippet}
								</Popover.Trigger>
								<Popover.Content align="center" class="w-60 p-3">
									<div class="flex flex-col gap-3">
										<div class="flex items-center justify-between text-xs">
											<span class="text-muted-foreground">{t.player.speed}</span>
											<span class="font-mono font-medium tabular-nums">
												{player.speed.toFixed(2).replace(/\.00$/, '').replace(/(\.\d)0$/, '$1')}x
											</span>
										</div>
										<Slider
											type="single"
											value={player.speed}
											min={0.5}
											max={3}
											step={0.05}
											onValueChange={(value) => setSpeed(value)}
											aria-label={t.player.speed}
										/>
										<div class="grid grid-cols-3 gap-1">
											{#each PLAYBACK_SPEEDS as rate (rate)}
												<Button
													size="xs"
													variant={Math.abs(player.speed - rate) < 0.01 ? 'default' : 'ghost'}
													class="font-mono tabular-nums"
													onclick={() => setSpeed(rate)}
												>
													{rate}x
												</Button>
											{/each}
										</div>
									</div>
								</Popover.Content>
							</Popover.Root>

							<Popover.Root>
								<Popover.Trigger>
									{#snippet child({ props })}
										<Button
											{...props}
											variant={sleepBadge ? 'secondary' : 'ghost'}
											size="sm"
											class={sleepBadge ? '' : 'text-muted-foreground hover:text-foreground'}
										>
											<MoonIcon data-icon="inline-start" />
											{sleepBadge ?? t.player.sleepTimer}
										</Button>
									{/snippet}
								</Popover.Trigger>
								<Popover.Content align="center" class="w-52 p-2">
									<div class="flex flex-col gap-1">
										<Button
											size="sm"
											variant={player.sleepMode === 'off' ? 'secondary' : 'ghost'}
											class="justify-start"
											onclick={clearSleepTimer}
										>
											{t.player.sleepOff}
										</Button>
										{#each SLEEP_PRESETS as mins (mins)}
											<Button
												size="sm"
												variant="ghost"
												class="justify-start font-mono tabular-nums"
												onclick={() => setSleepTimerMinutes(mins)}
											>
												{mins}{t.common.minutes}
											</Button>
										{/each}
										<Button
											size="sm"
											variant={player.sleepMode === 'end_of_episode' ? 'secondary' : 'ghost'}
											class="justify-start"
											onclick={setSleepEndOfEpisode}
										>
											{t.player.sleepEndOfEpisode}
										</Button>
									</div>
								</Popover.Content>
							</Popover.Root>

							<Button
								size="sm"
								variant={player.autoPlay ? 'secondary' : 'ghost'}
								class={player.autoPlay ? '' : 'text-muted-foreground hover:text-foreground'}
								onclick={toggleAutoPlay}
							>
								{t.player.autoPlay}
							</Button>
							<Button
								size="sm"
								variant={player.voiceBoost ? 'secondary' : 'ghost'}
								class={player.voiceBoost ? '' : 'text-muted-foreground hover:text-foreground'}
								onclick={() => {
									const ok = toggleVoiceBoost();
									if (!ok) {
										toast(t.player.voiceBoostRequiresLocal);
									}
								}}
							>
								{t.player.voiceBoost}
							</Button>
						</div>

						<div class="hidden w-full max-w-xs items-center gap-2 sm:flex">
							<Button variant="ghost" size="icon-xs" onclick={toggleMute} aria-label={t.player.mute}>
								{#if player.muted || player.volume === 0}
									<VolumeXIcon />
								{:else}
									<Volume2Icon />
								{/if}
							</Button>
							<Slider
								type="single"
								class="flex-1"
								value={player.muted ? 0 : player.volume}
								min={0}
								max={1}
								step={0.05}
								onValueChange={(value) => setVolume(value)}
								aria-label={t.player.volume}
							/>
						</div>
					</div>

					<!-- Right: Feishin-style tabbed panel -->
					<div class="flex h-full max-h-[65vh] min-h-72 flex-col lg:col-span-6 lg:max-h-[70vh]">
						<Tabs.Root value={activeSheetTab} onValueChange={handleSheetTabChange} class="flex min-h-0 flex-1 flex-col gap-4">
							<div class="border-b border-border/60 pb-3">
								<Tabs.List class="grid w-full shrink-0 grid-cols-2 sm:inline-flex sm:w-fit">
									<Tabs.Trigger value="queue">{t.player.tabQueue}</Tabs.Trigger>
									<Tabs.Trigger value="notes">{t.player.tabNotes}</Tabs.Trigger>
									<Tabs.Trigger value="chapters">{t.player.tabChapters}</Tabs.Trigger>
									<Tabs.Trigger value="bookmarks">{t.bookmarks.title}</Tabs.Trigger>
								</Tabs.List>
							</div>

							<div class="quiet-scrollbar min-h-0 flex-1 overflow-y-auto pe-3">
								<Tabs.Content value="queue" class="mt-0 flex flex-col gap-2">
									{#if queueLoading}
										<p class="text-sm text-muted-foreground">{t.common.loading}</p>
									{:else if queueItems.length === 0}
										<p class="py-6 text-sm text-muted-foreground">{t.player.queueEmpty}</p>
									{:else}
										<ul class="divide-y divide-border border-y border-border">
											{#each queueItems as item, idx (item.id)}
												<li class="flex items-center justify-between gap-2 py-3 transition-colors hover:bg-muted/40">
													<button
														type="button"
														onclick={() => {
															playEpisode(item.episode, item.playback_position_seconds);
															void loadQueuePreview();
														}}
														class="flex min-w-0 flex-1 items-center gap-3 text-start"
													>
														{#if item.episode.image_url}
															<img
																src={item.episode.image_url}
																alt=""
																loading="lazy"
																decoding="async"
																class="size-10 shrink-0 rounded object-cover"
															/>
														{:else}
															<div class="size-10 shrink-0 rounded bg-secondary"></div>
														{/if}
														<span class="min-w-0 flex-1 truncate text-sm font-medium">{item.episode.title}</span>
													</button>
													<span class="hidden shrink-0 font-mono text-xs text-muted-foreground tabular-nums sm:inline">
														{formatDuration(item.remaining_seconds)}
													</span>
													<div class="flex shrink-0 items-center gap-0.5">
														<Button
															size="icon-xs"
															variant="ghost"
															disabled={idx === 0}
															onclick={() => void moveQueueItem(idx, -1)}
															aria-label={t.queue.moveUp}
															title={t.queue.moveUp}
														>
															<ArrowUpIcon />
														</Button>
														<Button
															size="icon-xs"
															variant="ghost"
															disabled={idx === queueItems.length - 1}
															onclick={() => void moveQueueItem(idx, 1)}
															aria-label={t.queue.moveDown}
															title={t.queue.moveDown}
														>
															<ArrowDownIcon />
														</Button>
														<Button
															size="icon-xs"
															variant="ghost"
															onclick={() => void removeQueueItem(item)}
															aria-label={t.queue.remove}
															title={t.queue.remove}
														>
															<Trash2Icon />
														</Button>
													</div>
												</li>
											{/each}
										</ul>
									{/if}
								</Tabs.Content>

								<Tabs.Content value="notes" class="mt-0">
									{#if notesLoading}
										<p class="text-sm text-muted-foreground">{t.common.loading}</p>
									{:else if !activeNotesText.trim()}
										<p class="py-6 text-sm text-muted-foreground">{t.episode.noShowNotes}</p>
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
														onclick={() => seekTo(segment.seconds)}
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
								</Tabs.Content>

								<Tabs.Content value="bookmarks" class="mt-0 flex flex-col gap-3">
									<Button size="sm" variant="outline" class="w-fit" onclick={openBookmarkDialog}>
										<BookmarkPlusIcon data-icon="inline-start" />
										{t.bookmarks.add}
									</Button>
									{#if bookmarksLoading}
										<p class="text-sm text-muted-foreground">{t.common.loading}</p>
									{:else if bookmarks.length === 0}
										<p class="py-6 text-sm text-muted-foreground">{t.bookmarks.empty}</p>
									{:else}
										<ul class="divide-y divide-border border-y border-border">
											{#each bookmarks as bookmark (bookmark.id)}
												<li class="flex items-start justify-between gap-3 py-3">
													<button
														type="button"
														onclick={() => playFromBookmark(bookmark)}
														title={t.bookmarks.playFrom}
														class="flex min-w-0 flex-1 items-start gap-3 text-start"
													>
														<span class="shrink-0 rounded px-1 font-mono text-xs text-primary tabular-nums underline decoration-primary/40 underline-offset-2 hover:bg-muted">
															{formatDuration(bookmark.position_seconds)}
														</span>
														{#if bookmark.note}
															<span class="min-w-0 flex-1 whitespace-pre-wrap break-words text-sm leading-6 text-foreground/90">
																{bookmark.note}
															</span>
														{/if}
													</button>
													<Button
														size="icon-xs"
														variant="ghost"
														onclick={() => void deleteBookmark(bookmark)}
														aria-label={t.common.delete}
														title={t.common.delete}
													>
														<Trash2Icon />
													</Button>
												</li>
											{/each}
										</ul>
									{/if}
								</Tabs.Content>

								<Tabs.Content value="chapters" class="mt-0">
									{#if player.chapters.length === 0}
										<p class="py-6 text-sm text-muted-foreground">{t.player.chaptersEmpty}</p>
									{:else}
										<ul class="divide-y divide-border border-y border-border">
											{#each player.chapters as chapter, index (index)}
												<li>
													<button
														type="button"
														onclick={() => seekTo(chapter.start_time)}
														class="flex w-full items-center justify-between gap-3 py-3 text-start text-sm transition-colors hover:bg-muted/40"
													>
														<span class="flex min-w-0 items-center gap-2.5">
															<span
																class="size-2 shrink-0 rounded-full {index === activeChapterIndex
																	? 'bg-primary'
																	: 'bg-transparent'}"
																aria-hidden="true"
															></span>
															<span class="truncate {index === activeChapterIndex ? 'font-medium text-foreground' : 'text-muted-foreground'}">
																{chapter.title}
															</span>
														</span>
														<span class="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
															{formatDuration(chapter.start_time)}
														</span>
													</button>
												</li>
											{/each}
										</ul>
									{/if}
								</Tabs.Content>
							</div>
						</Tabs.Root>

						<div class="mt-4 flex shrink-0 flex-wrap items-center gap-x-4 gap-y-2 border-t border-border/60 pt-3 text-xs text-muted-foreground">
							{#each shortcutHints as hint (hint.label)}
								<span class="inline-flex items-center gap-1.5">
									<span class="inline-flex items-center gap-1">
										{#each hint.keys as key, ki (key)}
											{#if ki > 0}<span class="text-muted-foreground/60">/</span>{/if}
											<kbd class="inline-flex min-w-5 items-center justify-center rounded border border-border/80 bg-secondary/70 px-1.5 py-0.5 font-mono text-[11px] leading-none font-medium text-foreground/85 shadow-[0_1px_0_0_var(--border)]">{key}</kbd>
										{/each}
									</span>
									<span>{hint.label}</span>
								</span>
							{/each}
						</div>
					</div>
				</div>
			{/if}
		</div>
	</Sheet.Content>
</Sheet.Root>

{#if player.current}
	<BookmarkDialog
		bind:open={bookmarkDialogOpen}
		episodeId={player.current.id}
		defaultPosition={bookmarkPosition}
		onSaved={() => void loadBookmarksForCurrent()}
	/>
{/if}
