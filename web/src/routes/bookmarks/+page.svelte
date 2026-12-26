<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import * as Empty from '$lib/components/ui/empty';
	import { Textarea } from '$lib/components/ui/textarea';
	import {
		ApiClientError,
		apiRequest,
		authStore,
		type BookmarkWithEpisode,
		type EpisodeBookmark
	} from '$lib/api/client.svelte';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { broadcastSync, onSync } from '$lib/realtime.svelte';
	import { playEpisode } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import PlaylistPicker from '$lib/components/PlaylistPicker.svelte';
	import PlayIcon from '@lucide/svelte/icons/play';
	import PencilIcon from '@lucide/svelte/icons/pencil';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import UploadIcon from '@lucide/svelte/icons/upload';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';

	interface ImportBookmark {
		episode_guid: string | null;
		episode_id: number | null;
		position_seconds: number;
		note: string | null;
	}

	const t = $derived(messages());
	let bookmarks = $state.raw<BookmarkWithEpisode[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let editingId = $state<number | null>(null);
	let editingNote = $state('');
	let busyId = $state<number | null>(null);
	let importing = $state(false);
	let queueBusy = $state(false);
	let fileInputEl = $state<HTMLInputElement | null>(null);

	function isRecord(value: unknown): value is Record<string, unknown> {
		return typeof value === 'object' && value !== null;
	}

	function toImportBookmark(entry: unknown): ImportBookmark | null {
		if (!isRecord(entry)) return null;
		const position = typeof entry.position_seconds === 'number' ? Math.floor(entry.position_seconds) : null;
		if (position === null || position < 0) return null;
		const guid = typeof entry.episode_guid === 'string' && entry.episode_guid.trim() ? entry.episode_guid : null;
		const episodeId = typeof entry.episode_id === 'number' ? entry.episode_id : null;
		if (!guid && episodeId === null) return null;
		const note = typeof entry.note === 'string' ? entry.note : null;
		return { episode_guid: guid, episode_id: episodeId, position_seconds: position, note };
	}

	function exportBookmarks() {
		const payload = {
			version: 1,
			exported_at: new Date().toISOString(),
			bookmarks: bookmarks.map((bookmark) => ({
				episode_guid: bookmark.episode.guid,
				episode_id: bookmark.episode_id,
				podcast_title: bookmark.episode.podcast_title ?? null,
				episode_title: bookmark.episode.title,
				position_seconds: bookmark.position_seconds,
				note: bookmark.note,
				created_at: bookmark.created_at
			}))
		};
		const blob = new Blob([JSON.stringify(payload, null, 2)], { type: 'application/json' });
		const url = URL.createObjectURL(blob);
		const anchor = document.createElement('a');
		anchor.href = url;
		anchor.download = `mion-bookmarks-${new Date().toISOString().slice(0, 10)}.json`;
		anchor.click();
		URL.revokeObjectURL(url);
	}

	async function handleImportFile(event: Event) {
		const input = event.currentTarget as HTMLInputElement;
		const file = input.files?.[0];
		if (!file || importing) return;
		importing = true;
		try {
			const parsed: unknown = JSON.parse(await file.text());
			const rawList: unknown = Array.isArray(parsed) ? parsed : isRecord(parsed) ? parsed.bookmarks : null;
			if (!Array.isArray(rawList)) throw new Error('invalid');
			const items: ImportBookmark[] = [];
			for (const entry of rawList) {
				const item = toImportBookmark(entry);
				if (item) items.push(item);
			}
			if (items.length === 0) throw new Error('invalid');
			const result = await apiRequest<{ imported: number; skipped: number }>('/api/v1/bookmarks/import', {
				method: 'POST',
				body: JSON.stringify({ bookmarks: items })
			});
			toast(`${t.bookmarks.importDone}: ${result.imported}`);
			broadcastSync('bookmarks');
			await load();
		} catch {
			toast.error(t.bookmarks.importFailed);
		} finally {
			importing = false;
			input.value = '';
		}
	}

	async function addBookmarkToQueue(bookmark: BookmarkWithEpisode) {
		if (queueBusy) return;
		queueBusy = true;
		try {
			await apiRequest('/api/v1/queue', {
				method: 'POST',
				body: JSON.stringify({ episode_id: bookmark.episode_id, mode: 'append' })
			});
			toast(t.bookmarks.queued);
			broadcastSync('queue');
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			queueBusy = false;
		}
	}

	async function addAllBookmarksToQueue() {
		if (queueBusy || bookmarks.length === 0) return;
		queueBusy = true;
		const seen = new Set<number>();
		try {
			for (const bookmark of bookmarks) {
				if (seen.has(bookmark.episode_id)) continue;
				seen.add(bookmark.episode_id);
				await apiRequest('/api/v1/queue', {
					method: 'POST',
					body: JSON.stringify({ episode_id: bookmark.episode_id, mode: 'append' })
				});
			}
			toast(t.bookmarks.queuedAll);
			broadcastSync('queue');
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			queueBusy = false;
		}
	}

	async function load() {
		if (!authStore.token) {
			loading = false;
			return;
		}
		loading = true;
		error = null;
		try {
			bookmarks = await apiRequest<BookmarkWithEpisode[]>('/api/v1/bookmarks');
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			bookmarks = [];
		} finally {
			loading = false;
		}
	}

	function playFromBookmark(bookmark: BookmarkWithEpisode) {
		playEpisode(bookmark.episode, bookmark.position_seconds);
	}

	function startEdit(bookmark: BookmarkWithEpisode) {
		editingId = bookmark.id;
		editingNote = bookmark.note ?? '';
	}

	async function saveNote(bookmark: BookmarkWithEpisode) {
		if (busyId) return;
		busyId = bookmark.id;
		try {
			const updated = await apiRequest<EpisodeBookmark>(
				`/api/v1/episodes/${bookmark.episode_id}/bookmarks/${bookmark.id}`,
				{ method: 'PATCH', body: JSON.stringify({ note: editingNote }) }
			);
			bookmarks = bookmarks.map((item) =>
				item.id === updated.id ? { ...item, note: updated.note } : item
			);
			editingId = null;
			toast(t.bookmarks.updated);
			broadcastSync('bookmarks');
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			busyId = null;
		}
	}

	async function deleteBookmark(bookmark: BookmarkWithEpisode) {
		if (busyId) return;
		busyId = bookmark.id;
		try {
			await apiRequest(`/api/v1/episodes/${bookmark.episode_id}/bookmarks/${bookmark.id}`, {
				method: 'DELETE'
			});
			bookmarks = bookmarks.filter((item) => item.id !== bookmark.id);
			if (editingId === bookmark.id) editingId = null;
			toast(t.bookmarks.deleted);
			broadcastSync('bookmarks');
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		} finally {
			busyId = null;
		}
	}

	onMount(() => {
		void load();
		return onSync((kind) => {
			if (kind === 'bookmarks') void load();
		});
	});
</script>

<div class="flex flex-col gap-6">
	<header class="flex flex-wrap items-center justify-between gap-2">
		<h1 class="text-2xl font-semibold tracking-tight">{t.nav.bookmarks}</h1>
		<div class="flex flex-wrap items-center gap-2">
			<input
				bind:this={fileInputEl}
				type="file"
				accept="application/json,.json"
				class="hidden"
				onchange={handleImportFile}
			/>
			<Button size="sm" variant="outline" disabled={importing} onclick={() => fileInputEl?.click()}>
				<UploadIcon data-icon="inline-start" />
				{t.bookmarks.import}
			</Button>
			<Button size="sm" variant="outline" disabled={bookmarks.length === 0} onclick={exportBookmarks}>
				<DownloadIcon data-icon="inline-start" />
				{t.bookmarks.export}
			</Button>
			{#if bookmarks.length > 0}
				<Button size="sm" variant="outline" disabled={queueBusy} onclick={() => void addAllBookmarksToQueue()}>
					<ListPlusIcon data-icon="inline-start" />
					{t.bookmarks.addAllToQueue}
				</Button>
			{/if}
		</div>
	</header>

	{#if error}
		<p class="text-sm text-destructive">{error}</p>
	{/if}

	{#if loading}
		<p class="text-sm text-muted-foreground">{t.common.loading}</p>
	{:else if bookmarks.length === 0}
		<Empty.Root class="border-0 p-4">
			<Empty.Header>
				<Empty.Title>{t.bookmarks.empty}</Empty.Title>
			</Empty.Header>
			<Empty.Content class="flex-row justify-center gap-2">
				<Button href={withBase('/podcasts')} size="sm" variant="outline">{t.nav.podcasts}</Button>
				<Button href={withBase('/discover')} size="sm" variant="ghost">{t.nav.discover}</Button>
			</Empty.Content>
		</Empty.Root>
	{:else}
		<ul class="divide-y divide-border border-y border-border">
			{#each bookmarks as bookmark (bookmark.id)}
				<li class="flex flex-col gap-2 py-4">
					<div class="flex items-start gap-3">
						<a href={withBase(`/episodes/${bookmark.episode_id}`)} class="shrink-0 hover:opacity-85">
							{#if bookmark.episode.image_url}
								<img
									src={bookmark.episode.image_url}
									alt=""
									loading="lazy"
									decoding="async"
									class="size-12 rounded-md object-cover"
								/>
							{:else}
								<div class="size-12 rounded-md bg-secondary"></div>
							{/if}
						</a>
						<div class="flex min-w-0 flex-1 flex-col gap-0.5">
							<a
								href={withBase(`/episodes/${bookmark.episode_id}`)}
								class="truncate text-sm font-medium hover:underline"
							>
								{bookmark.episode.title}
							</a>
							{#if bookmark.episode.podcast_title}
								<span class="truncate text-xs text-muted-foreground">
									{bookmark.episode.podcast_title}
								</span>
							{/if}
						</div>
						<Button
							size="sm"
							variant="outline"
							onclick={() => playFromBookmark(bookmark)}
							title={t.bookmarks.playFrom}
						>
							<PlayIcon data-icon="inline-start" />
							<span class="font-mono tabular-nums">{formatDuration(bookmark.position_seconds)}</span>
						</Button>
					</div>

					{#if editingId === bookmark.id}
						<div class="flex flex-col gap-2 ps-15">
							<Textarea rows={2} bind:value={editingNote} placeholder={t.bookmarks.notePlaceholder} />
							<div class="flex gap-2">
								<Button size="xs" disabled={busyId === bookmark.id} onclick={() => void saveNote(bookmark)}>
									{t.common.save}
								</Button>
								<Button size="xs" variant="ghost" onclick={() => (editingId = null)}>
									{t.common.cancel}
								</Button>
							</div>
						</div>
					{:else}
						<div class="flex items-start justify-between gap-3 ps-15">
							{#if bookmark.note}
								<p class="whitespace-pre-wrap break-words text-sm leading-6 text-foreground/90">
									{bookmark.note}
								</p>
							{:else}
								<p class="text-sm text-muted-foreground">—</p>
							{/if}
							<div class="flex shrink-0 items-center gap-1">
								<PlaylistPicker episodeId={bookmark.episode_id} compact />
								<Button
									size="icon-xs"
									variant="ghost"
									disabled={queueBusy}
									onclick={() => void addBookmarkToQueue(bookmark)}
									aria-label={t.bookmarks.addToQueue}
									title={t.bookmarks.addToQueue}
								>
									<ListPlusIcon />
								</Button>
								<Button
									size="icon-xs"
									variant="ghost"
									onclick={() => startEdit(bookmark)}
									aria-label={t.bookmarks.edit}
									title={t.bookmarks.edit}
								>
									<PencilIcon />
								</Button>
								<Button
									size="icon-xs"
									variant="ghost"
									disabled={busyId === bookmark.id}
									onclick={() => void deleteBookmark(bookmark)}
									aria-label={t.common.delete}
									title={t.common.delete}
								>
									<Trash2Icon />
								</Button>
							</div>
						</div>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</div>
