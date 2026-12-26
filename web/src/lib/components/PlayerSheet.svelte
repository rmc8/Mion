<script lang="ts">
	import * as Popover from '$lib/components/ui/popover';
	import * as Sheet from '$lib/components/ui/sheet';
	import { toast } from 'svelte-sonner';
	import { Badge } from '$lib/components/ui/badge';
	import { Button } from '$lib/components/ui/button';
	import { Slider } from '$lib/components/ui/slider';
	import { messages } from '$lib/i18n/index.svelte';
	import type { EpisodeBookmark } from '$lib/api/client.svelte';
	import {
		PLAYBACK_SPEEDS,
		clearSleepTimer,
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
	import { deletePlayerBookmark, playerBookmarks } from '$lib/stores/playerBookmarks.svelte';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';
	import RotateCwIcon from '@lucide/svelte/icons/rotate-cw';
	import SkipForwardIcon from '@lucide/svelte/icons/skip-forward';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import Volume2Icon from '@lucide/svelte/icons/volume-2';
	import VolumeXIcon from '@lucide/svelte/icons/volume-x';
	import ChevronDownIcon from '@lucide/svelte/icons/chevron-down';
	import MarqueeText from '$lib/components/MarqueeText.svelte';
	import HardDriveIcon from '@lucide/svelte/icons/hard-drive';
	import PlayerSheetPanel from '$lib/components/PlayerSheetPanel.svelte';
	import { extractCoverAccent } from '$lib/utils/coverColor';

	let {
		open,
		onOpenChange,
		onAddBookmark
	}: {
		open: boolean;
		onOpenChange: (open: boolean) => void;
		onAddBookmark: () => void;
	} = $props();

	const t = $derived(messages());
	const SLEEP_PRESETS = [15, 30, 45, 60];

	let scrubbing = $state(false);
	let scrubPosition = $state(0);
	let sheetAccent = $state<string | null>(null);

	$effect(() => {
		const url = player.current?.image_url ?? null;
		if (!url) {
			sheetAccent = null;
			return;
		}
		let cancelled = false;
		void extractCoverAccent(url).then((accent) => {
			if (!cancelled && (player.current?.image_url ?? null) === url) {
				sheetAccent = accent;
			}
		});
		return () => {
			cancelled = true;
		};
	});

	const displayedPosition = $derived(scrubbing ? scrubPosition : player.position);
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
			const chapter = player.chapters[i];
			if (chapter && chapter.start_time <= player.position + 0.5) {
				currentIdx = i;
			} else {
				break;
			}
		}
		return currentIdx;
	});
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
		if (player.duration <= 0 || playerBookmarks.items.length === 0) return [];
		return playerBookmarks.items
			.map((bookmark) => ({
				pct: Math.max(0, Math.min(100, (bookmark.position_seconds / player.duration) * 100)),
				time: bookmark.position_seconds,
				note: bookmark.note
			}))
			.filter((dot) => dot.pct >= 0 && dot.pct <= 100);
	});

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

	async function deleteBookmark(bookmark: EpisodeBookmark) {
		const ok = await deletePlayerBookmark(bookmark);
		if (ok) toast(t.bookmarks.deleted);
		else toast.error(t.errors.NETWORK_ERROR);
	}

	function playFromBookmark(bookmark: EpisodeBookmark) {
		if (!player.current) return;
		seekEpisodeTo(player.current, bookmark.position_seconds);
	}

	function handleOpenChange(next: boolean) {
		onOpenChange(next);
	}

	let touchStartY: number | null = null;

	function handleTouchStart(event: TouchEvent) {
		touchStartY = event.touches[0]?.clientY ?? null;
	}

	function handleTouchEnd(event: TouchEvent) {
		if (touchStartY === null) return;
		const startY = touchStartY;
		touchStartY = null;
		const endY = event.changedTouches[0]?.clientY ?? startY;
		if (endY - startY > 80) handleOpenChange(false);
	}
</script>

<Sheet.Root open={open} onOpenChange={handleOpenChange}>
	<Sheet.Content
		side="bottom"
		showCloseButton={false}
		class="inset-0 h-dvh w-screen max-w-none flex flex-col gap-0 overflow-hidden rounded-none border-0 p-0"
	>
		<div
			class="flex h-full w-full flex-col overflow-y-auto bg-background lg:overflow-hidden"
			style={sheetAccent
				? `background-image: radial-gradient(120% 120% at 50% 0%, rgb(${sheetAccent} / 0.16), transparent 62%);`
				: undefined}
		>
			<div
				role="presentation"
				class="mx-auto flex h-14 w-full max-w-6xl shrink-0 items-center justify-between px-4 sm:px-6"
				ontouchstart={handleTouchStart}
				ontouchend={handleTouchEnd}
			>
				<Button
					variant="ghost"
					size="icon-sm"
					onclick={() => handleOpenChange(false)}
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
				<div class="player-sheet-grid mx-auto grid w-full max-w-5xl flex-1 grid-cols-1 gap-8 px-6 py-4 lg:grid-cols-12 lg:items-center lg:gap-14 lg:py-6">
					<!-- Left: Artwork + Title + Transport -->
					<div class="player-sheet-main flex flex-col items-center gap-4 lg:col-span-6 lg:gap-5">
						{#if player.current.image_url}
							<img
								src={player.current.image_url}
								alt=""
								loading="lazy"
								decoding="async"
								class="player-sheet-artwork size-[min(16rem,36dvh)] rounded-2xl object-cover shadow-md ring-1 ring-border/70 sm:size-[min(18rem,38dvh)] lg:size-[min(20rem,38dvh)]"
							/>
						{:else}
							<div class="player-sheet-artwork size-[min(16rem,36dvh)] rounded-2xl bg-secondary shadow-md ring-1 ring-border/70 sm:size-[min(18rem,38dvh)] lg:size-[min(20rem,38dvh)]"></div>
						{/if}

						<div class="flex w-full max-w-md flex-col items-center gap-1.5 text-center">
							<MarqueeText text={player.current.title} class="text-center">
								<a
									href={withBase(`/episodes/${player.current.id}`)}
									onclick={() => handleOpenChange(false)}
									class="text-xl leading-snug font-semibold tracking-tight hover:underline sm:text-2xl"
								>
									{player.current.title}
								</a>
							</MarqueeText>
							{#if player.current.podcast_title}
								<MarqueeText text={player.current.podcast_title} class="text-center">
									<a
										href={withBase(`/podcasts/${player.current.podcast_id}`)}
										onclick={() => handleOpenChange(false)}
										class="text-sm text-foreground/75 hover:text-foreground"
									>
										{player.current.podcast_title}
									</a>
								</MarqueeText>
							{/if}
							{#if activeChapterIndex >= 0 && player.chapters[activeChapterIndex]}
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
									aria-label={t.common.seek}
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

					<PlayerSheetPanel
						{open}
						{activeChapterIndex}
						bookmarks={playerBookmarks.items}
						bookmarksLoading={playerBookmarks.loading}
						{onAddBookmark}
						onDeleteBookmark={(bookmark) => void deleteBookmark(bookmark)}
						onPlayBookmark={playFromBookmark}
					/>
				</div>
			{/if}
		</div>
	</Sheet.Content>
</Sheet.Root>
