<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Textarea } from '$lib/components/ui/textarea';
	import * as Empty from '$lib/components/ui/empty';
	import { messages } from '$lib/i18n/index.svelte';
	import {
		apiRequest,
		authStore,
		type Episode,
		type EpisodeBookmark
	} from '$lib/api/client.svelte';
	import { ensureActiveShare } from '$lib/api/shares';
	import { seekEpisodeTo } from '$lib/stores/player.svelte';
	import { onSync } from '$lib/realtime.svelte';
	import { formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import BookmarkDialog from '$lib/components/BookmarkDialog.svelte';
	import PlaylistPicker from '$lib/components/PlaylistPicker.svelte';
	import BookmarkPlusIcon from '@lucide/svelte/icons/bookmark-plus';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import Share2Icon from '@lucide/svelte/icons/share-2';

	let {
		episode,
		defaultPosition
	}: {
		episode: Episode;
		defaultPosition: () => number;
	} = $props();

	const t = $derived(messages());
	const episodeId = $derived(episode.id);

	let bookmarks = $state.raw<EpisodeBookmark[]>([]);
	let bookmarksLoading = $state(false);
	let bookmarkDialogOpen = $state(false);
	let bookmarkDefaultPosition = $state(0);
	let bookmarkDialog = $state<ReturnType<typeof BookmarkDialog> | null>(null);
	let editingBookmarkId = $state<number | null>(null);
	let editingNote = $state('');
	let bookmarkBusy = $state<number | null>(null);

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
		bookmarkDefaultPosition = defaultPosition();
		bookmarkDialogOpen = true;
		bookmarkDialog?.resetForm(bookmarkDefaultPosition);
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
			const share = await ensureActiveShare(episodeId);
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

	$effect(() => {
		editingBookmarkId = null;
		void loadBookmarks(episodeId);
	});

	$effect(() => {
		return onSync((kind) => {
			if (kind === 'bookmarks') void loadBookmarks(episodeId);
		});
	});
</script>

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
		<Empty.Root class="border-0 p-4">
			<Empty.Header>
				<Empty.Title>{t.bookmarks.empty}</Empty.Title>
			</Empty.Header>
		</Empty.Root>
	{:else}
		<ul class="divide-y divide-border border-y border-border">
			{#each bookmarks as bookmark (bookmark.id)}
				<li class="flex flex-col gap-2 py-3">
					<div class="flex items-start gap-3">
						<button
							type="button"
							onclick={() => seekEpisodeTo(episode, bookmark.position_seconds)}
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
								<PlaylistPicker episodeId={bookmark.episode_id} compact />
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
	bind:this={bookmarkDialog}
	bind:open={bookmarkDialogOpen}
	{episodeId}
	defaultPosition={bookmarkDefaultPosition}
	onSaved={() => void loadBookmarks(episodeId)}
/>
