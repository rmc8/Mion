<script lang="ts">
	import * as Tabs from '$lib/components/ui/tabs';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import * as Empty from '$lib/components/ui/empty';
	import PlayerSearchTab from '$lib/components/PlayerSearchTab.svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import { cn } from '$lib/utils';
	import {
		apiRequest,
		authStore,
		type Episode,
		type EpisodeBookmark,
		type QueueItemView,
		type QueueResponse
	} from '$lib/api/client.svelte';
	import { playEpisode, player, seekTo } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import { tokenizeShowNotes } from '$lib/utils/show-notes';
	import { onSync } from '$lib/realtime.svelte';
	import BookmarkPlusIcon from '@lucide/svelte/icons/bookmark-plus';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';

	let {
		open,
		activeChapterIndex,
		bookmarks,
		bookmarksLoading,
		onAddBookmark,
		onDeleteBookmark,
		onPlayBookmark
	}: {
		open: boolean;
		activeChapterIndex: number;
		bookmarks: EpisodeBookmark[];
		bookmarksLoading: boolean;
		onAddBookmark: () => void;
		onDeleteBookmark: (bookmark: EpisodeBookmark) => void;
		onPlayBookmark: (bookmark: EpisodeBookmark) => void;
	} = $props();

	const t = $derived(messages());
	const shortcutHints = $derived(
		t.player.shortcutsHint
			.split(/[、,]/)
			.map((part) => part.trim())
			.filter(Boolean)
			.map((part) => {
				const match = part.match(/^([A-Za-z←→[\]?-]+(?:\s*\/\s*[A-Za-z←→[\]?-]+)*)\s+(.+)$/);
				const rawKeys = match?.[1];
				const rawLabel = match?.[2];
				if (!rawKeys || !rawLabel) return { keys: [] as string[], label: part };
				const keys = rawKeys
					.replace(/\s*\/\s*/g, '/')
					.split('/')
					.map((k) => k.trim())
					.filter(Boolean);
				return { keys, label: rawLabel.trim() };
			})
	);

	let activeSheetTab = $state('queue');
	let queueItems = $state.raw<QueueItemView[]>([]);
	let queueLoading = $state(false);
	let notesCache = $state<Record<number, string>>({});
	let notesLoading = $state(false);
	const activeNotesText = $derived(player.current ? (notesCache[player.current.id] ?? '') : '');
	const noteSegments = $derived(tokenizeShowNotes(activeNotesText));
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
		if (moved === undefined) return;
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

	function handleSheetTabChange(next: string) {
		activeSheetTab = next;
		if (next === 'notes') {
			void loadNotesForCurrent();
		} else if (next === 'queue') {
			void loadQueuePreview();
		}
	}

	$effect(() => {
		if (open) {
			void loadQueuePreview();
			if (activeSheetTab === 'notes') {
				void loadNotesForCurrent();
			}
		}
	});

	$effect(() => {
		return onSync((kind) => {
			if (kind === 'queue' && open && activeSheetTab === 'queue') {
				void loadQueuePreview();
			}
		});
	});
</script>

<div class="flex h-full max-h-[65vh] min-h-72 flex-col lg:col-span-6 lg:max-h-[70vh]">
	<Tabs.Root value={activeSheetTab} onValueChange={handleSheetTabChange} class="flex min-h-0 flex-1 flex-col gap-4">
		<div class="border-b border-border/60 pb-3">
			<Tabs.List class="flex w-full shrink-0 flex-wrap sm:inline-flex sm:w-fit">
				<Tabs.Trigger value="queue">{t.player.tabQueue}</Tabs.Trigger>
				<Tabs.Trigger value="search">{t.nav.search}</Tabs.Trigger>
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

			<Tabs.Content value="search" class="mt-0 flex flex-col gap-3">
				<PlayerSearchTab onQueued={() => void loadQueuePreview()} />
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
				<Button size="sm" variant="outline" class="w-fit" onclick={onAddBookmark}>
					<BookmarkPlusIcon data-icon="inline-start" />
					{t.bookmarks.add}
				</Button>
				{#if bookmarksLoading}
					<p class="text-sm text-muted-foreground">{t.common.loading}</p>
				{:else if bookmarks.length === 0}
					<Empty.Root class="border-0 p-4">
						<Empty.Header>
							<Empty.Title>{t.bookmarks.empty}</Empty.Title>
						</Empty.Header>
					</Empty.Root>
				{:else}
					<ul class="divide-y divide-border border-y border-border">
						{#each bookmarks as bookmark (bookmark.id)}
							<li class="flex items-start justify-between gap-3 py-3">
								<button
									type="button"
									onclick={() => onPlayBookmark(bookmark)}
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
									onclick={() => onDeleteBookmark(bookmark)}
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
											class={cn(
												'size-2 shrink-0 rounded-full',
												index === activeChapterIndex ? 'bg-primary' : 'bg-transparent'
											)}
											aria-hidden="true"
										></span>
										<span
											class={cn(
												'truncate',
												index === activeChapterIndex
													? 'font-medium text-foreground'
													: 'text-muted-foreground'
											)}
										>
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
