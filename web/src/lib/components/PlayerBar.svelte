<script lang="ts">
	import { Separator } from '$lib/components/ui/separator';
	import { Slider } from '$lib/components/ui/slider';
	import { messages } from '$lib/i18n/index.svelte';
	import { player, seekTo } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import { cn } from '$lib/utils';
	import { onSync } from '$lib/realtime.svelte';
	import { authStore } from '$lib/api/client.svelte';
	import { bookmarkQuickAdd, consumeQuickBookmark } from '$lib/stores/bookmarkQuickAdd.svelte';
	import { loadPlayerBookmarks, playerBookmarks } from '$lib/stores/playerBookmarks.svelte';
	import BookmarkDialog from '$lib/components/BookmarkDialog.svelte';
	import PlayerDesktopBar from '$lib/components/PlayerDesktopBar.svelte';
	import PlayerSheet from '$lib/components/PlayerSheet.svelte';

	let sheetOpen = $state(false);
	let scrubbing = $state(false);
	let scrubPosition = $state(0);
	let bookmarkDialogOpen = $state(false);
	let bookmarkPosition = $state(0);
	let bookmarkDialog = $state<ReturnType<typeof BookmarkDialog> | null>(null);
	const t = $derived(messages());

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

	function openBookmarkDialog() {
		if (!player.current) return;
		bookmarkPosition = Math.floor(player.position);
		bookmarkDialogOpen = true;
		bookmarkDialog?.resetForm(bookmarkPosition);
	}

	function refreshBookmarks() {
		const currentId = player.current?.id;
		if (currentId) void loadPlayerBookmarks(currentId, true);
	}

	$effect(() => {
		const currentId = player.current?.id ?? 0;
		void loadPlayerBookmarks(currentId);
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
				refreshBookmarks();
			}
		});
	});

	function handleSheetOpenChange(next: boolean) {
		sheetOpen = next;
	}
</script>

{#if player.current}
<footer
	class={cn(
		'fixed inset-x-0 z-20 bg-background',
		authStore.token ? 'bottom-14 sm:bottom-0 lg:ps-[var(--mion-sidebar-width,14rem)]' : 'bottom-0'
	)}
>
	<Separator />

	<div class="mx-auto w-full max-w-6xl px-4 pt-1 sm:px-6 md:hidden">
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
				<span
					class="pointer-events-none absolute top-1/2 size-1 -translate-x-1/2 -translate-y-1/2 rounded-full bg-foreground/60"
					style="left: {dot.pct}%"
					title={dot.title}
					aria-hidden="true"
				></span>
			{/each}
			{#each bookmarkDots as dot, i (i)}
				<button
					type="button"
					class="absolute top-1/2 size-1.5 -translate-x-1/2 -translate-y-1/2 rounded-full bg-primary ring-1 ring-background"
					style="left: {dot.pct}%"
					title={`${formatDuration(dot.time)}${dot.note ? ` · ${dot.note}` : ''}`}
					onclick={() => seekTo(dot.time)}
					aria-label={`${t.bookmarks.playFrom} ${formatDuration(dot.time)}`}
				></button>
			{/each}
		</div>
	</div>

	<PlayerDesktopBar
		{displayedPosition}
		{displaySecondary}
		{sleepBadge}
		{chapterDots}
		{bookmarkDots}
		onSeekStart={handleSeekStart}
		onSeekChange={handleSeekChange}
		onSeekCommit={handleSeekCommit}
		onOpenBookmark={openBookmarkDialog}
		onExpand={() => handleSheetOpenChange(true)}
	/>
</footer>
{/if}

<PlayerSheet
	open={sheetOpen}
	onOpenChange={handleSheetOpenChange}
	onAddBookmark={openBookmarkDialog}
/>

{#if player.current}
	<BookmarkDialog
		bind:this={bookmarkDialog}
		bind:open={bookmarkDialogOpen}
		episodeId={player.current.id}
		defaultPosition={bookmarkPosition}
		onSaved={refreshBookmarks}
	/>
{/if}
