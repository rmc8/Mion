<script lang="ts">
	import * as Popover from '$lib/components/ui/popover';
	import { Button } from '$lib/components/ui/button';
	import { Slider } from '$lib/components/ui/slider';
	import { messages } from '$lib/i18n/index.svelte';
	import { toast } from 'svelte-sonner';
	import { PLAYBACK_SPEEDS, clearSleepTimer, player, playNextInQueue, setSleepEndOfEpisode, setSleepTimerMinutes, setSpeed, setVolume, skipBy, toggleMute, togglePlay, toggleShowRemaining } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PauseIcon from '@lucide/svelte/icons/pause';
	import RotateCcwIcon from '@lucide/svelte/icons/rotate-ccw';
	import RotateCwIcon from '@lucide/svelte/icons/rotate-cw';
	import SkipForwardIcon from '@lucide/svelte/icons/skip-forward';
	import MoonIcon from '@lucide/svelte/icons/moon';
	import Volume2Icon from '@lucide/svelte/icons/volume-2';
	import VolumeXIcon from '@lucide/svelte/icons/volume-x';
	import ChevronUpIcon from '@lucide/svelte/icons/chevron-up';
	import BookmarkPlusIcon from '@lucide/svelte/icons/bookmark-plus';
	import HardDriveIcon from '@lucide/svelte/icons/hard-drive';
	import CastIcon from '@lucide/svelte/icons/cast';
	import { castAvailable, castState, startCast, stopCast } from '$lib/cast.svelte';

	interface ChapterDot {
		pct: number;
		title: string;
		start: number;
	}

	interface BookmarkDot {
		pct: number;
		time: number;
		note: string | null;
	}

	let {
		displayedPosition,
		displaySecondary,
		sleepBadge,
		chapterDots,
		bookmarkDots,
		onSeekStart,
		onSeekChange,
		onSeekCommit,
		onOpenBookmark,
		onExpand
	}: {
		displayedPosition: number;
		displaySecondary: string;
		sleepBadge: string | null;
		chapterDots: ChapterDot[];
		bookmarkDots: BookmarkDot[];
		onSeekStart: () => void;
		onSeekChange: (value: number) => void;
		onSeekCommit: (value: number) => void;
		onOpenBookmark: () => void;
		onExpand: () => void;
	} = $props();

	const t = $derived(messages());
	const canCast = castAvailable();
	const SLEEP_PRESETS = [15, 30, 45, 60];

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

<div class="mx-auto flex h-16 max-w-6xl items-center justify-between gap-3 px-4 sm:px-6">
	<!-- Left: artwork + title + time -->
	<div class="flex min-w-0 flex-1 items-center gap-3">
		{#if player.current}
			<button
				type="button"
				onclick={onExpand}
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
					onclick={onExpand}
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
					onValueChange={onSeekChange}
					onValueCommit={onSeekCommit}
					aria-label={t.common.seek}
					onpointerdown={onSeekStart}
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
				onclick={onOpenBookmark}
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
				onclick={onExpand}
				aria-label={t.player.expand}
			>
				<ChevronUpIcon />
			</Button>
		</div>
	{/if}
</div>
