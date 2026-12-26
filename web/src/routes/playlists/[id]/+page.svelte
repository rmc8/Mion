<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as Card from '$lib/components/ui/card';
	import * as Empty from '$lib/components/ui/empty';
	import * as Field from '$lib/components/ui/field';
	import { ApiClientError, apiRequest, authStore, type PlaylistDetailResponse, type PlaylistDetailItem } from '$lib/api/client.svelte';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { broadcastSync, onSync } from '$lib/realtime.svelte';
	import { playEpisode } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import { DragReorder } from '$lib/utils/drag-reorder.svelte';
	import { withBase } from '$lib/api/base';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
	import PlayIcon from '@lucide/svelte/icons/play';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import ListStartIcon from '@lucide/svelte/icons/list-start';
	import GripVerticalIcon from '@lucide/svelte/icons/grip-vertical';

	const t = $derived(messages());
	const playlistId = $derived(Number(page.params.id));
	let playlist = $state<PlaylistDetailResponse['playlist'] | null>(null);
	let items = $state.raw<PlaylistDetailItem[]>([]);
	let name = $state('');
	let description = $state('');
	let loading = $state(true);
	let error = $state<string | null>(null);
	let saving = $state(false);
	const drag = new DragReorder((from, to) => void reorder(from, to));

	async function load() {
		if (!authStore.token || !Number.isFinite(playlistId)) {
			loading = false;
			return;
		}
		try {
			const res = await apiRequest<PlaylistDetailResponse>(`/api/v1/playlists/${playlistId}`);
			playlist = res.playlist;
			items = res.items;
			name = res.playlist.name;
			description = res.playlist.description ?? '';
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			loading = false;
		}
	}

	async function save(event: SubmitEvent) {
		event.preventDefault();
		if (!playlist || !name.trim()) return;
		saving = true;
		try {
			playlist = await apiRequest<typeof playlist>(`/api/v1/playlists/${playlist.id}`, {
				method: 'PATCH',
				body: JSON.stringify({ name: name.trim(), description: description.trim() || null })
			});
			broadcastSync('playlists');
			toast(t.playlistPage.saved);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			saving = false;
		}
	}

	async function enqueueAll() {
		if (!playlist) return;
		try {
			await apiRequest(`/api/v1/playlists/${playlist.id}/queue`, {
				method: 'POST',
				body: JSON.stringify({ mode: 'append' })
			});
			broadcastSync('queue');
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	async function reorder(from: number, to: number) {
		if (!playlist || from === to || from < 0 || to < 0 || from >= items.length || to >= items.length) return;
		const next = [...items];
		const [moved] = next.splice(from, 1);
		if (moved === undefined) return;
		next.splice(to, 0, moved);
		items = next;
		try {
			await apiRequest(`/api/v1/playlists/${playlist.id}/reorder`, {
				method: 'PUT',
				body: JSON.stringify({ episode_ids: next.map((item) => item.episode_id) })
			});
			broadcastSync('playlists');
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
			await load();
		}
	}

	function move(index: number, delta: number) {
		void reorder(index, index + delta);
	}

	async function remove(episodeId: number) {
		if (!playlist) return;
		try {
			await apiRequest(`/api/v1/playlists/${playlist.id}/items/${episodeId}`, { method: 'DELETE' });
			items = items.filter((item) => item.episode_id !== episodeId);
			broadcastSync('playlists');
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	onMount(() => {
		void load();
		return onSync((kind) => {
			if (kind === 'playlists' && !saving) void load();
		});
	});
</script>

<div class="flex flex-col gap-6">
	<a href={withBase('/playlists')} class="inline-flex w-fit items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground">
		<ArrowLeftIcon class="size-4" />
		<span>{t.playlistPage.back}</span>
	</a>

	{#if loading}
		<p class="text-sm text-muted-foreground">{t.common.loading}</p>
	{:else if error && !playlist}
		<p class="text-sm text-destructive">{error}</p>
	{:else if playlist}
		<header class="flex flex-wrap items-end justify-between gap-4">
			<div class="flex flex-col gap-1">
				<h1 class="text-2xl font-semibold tracking-tight">{playlist.name}</h1>
				{#if playlist.description}
					<p class="text-sm text-muted-foreground">{playlist.description}</p>
				{/if}
			</div>
			<Button variant="secondary" size="sm" onclick={() => void enqueueAll()}>
				<ListStartIcon data-icon="inline-start" />
				{t.playlists.enqueueAll}
			</Button>
		</header>

		<Card.Root class="gap-3 py-4">
			<Card.Content class="px-4">
				<form class="flex max-w-2xl flex-col gap-3" onsubmit={save}>
					<h2 class="text-sm font-medium">{t.playlistPage.edit}</h2>
					<Field.FieldGroup>
						<Field.Field>
							<Field.FieldLabel for="playlist-name">{t.playlistPage.name}</Field.FieldLabel>
							<Input id="playlist-name" bind:value={name} required />
						</Field.Field>
						<Field.Field>
							<Field.FieldLabel for="playlist-description">
								{t.playlistPage.description}
							</Field.FieldLabel>
							<Input id="playlist-description" bind:value={description} />
						</Field.Field>
					</Field.FieldGroup>
					<Button type="submit" size="sm" class="w-fit" disabled={saving || !name.trim()}>
						{saving ? t.common.loading : t.playlistPage.save}
					</Button>
				</form>
			</Card.Content>
		</Card.Root>

		{#if items.length === 0}
			<Empty.Root class="p-4">
				<Empty.Header>
					<Empty.Title>{t.playlistPage.empty}</Empty.Title>
				</Empty.Header>
			</Empty.Root>
		{:else}
			<div class="flex flex-col gap-2">
				{#each items as item, index (item.id)}
					<div class="relative">
						{#if drag.isDropGap(index)}
							<div class="pointer-events-none absolute inset-x-0 -top-1 z-10 h-0.5 rounded-full bg-primary" aria-hidden="true"></div>
						{/if}
						<Card.Root
							class="py-3 transition-[background-color,border-color,box-shadow,opacity] duration-150 {drag.rowClass(index)}"
							ondragstart={(event) => drag.start(event, index)}
							ondragover={(event) => drag.over(event, index)}
							ondrop={(event) => drag.drop(event, index)}
							ondragend={() => drag.end()}
						>
						<Card.Content class="flex items-center justify-between gap-4 px-4">
							<div class="flex min-w-0 items-center gap-3">
								{#if items.length > 1}
									<span
										class="hidden size-5 shrink-0 cursor-grab items-center justify-center text-muted-foreground/60 active:cursor-grabbing sm:flex"
										title={t.queue.dragToReorder}
										draggable="true"
										aria-hidden="true"
									>
										<GripVerticalIcon class="size-4" />
									</span>
								{/if}
								<span class="w-5 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">{index + 1}</span>
								{#if item.episode}
								<a href={withBase(`/episodes/${item.episode.id}`)} class="shrink-0 hover:opacity-85">
								{#if item.episode.image_url}
								<img src={item.episode.image_url} alt="" loading="lazy" decoding="async" draggable="false" class="size-10 rounded object-cover" />
										{:else}
											<div class="size-10 rounded bg-secondary"></div>
										{/if}
									</a>
									<a href={withBase(`/episodes/${item.episode.id}`)} class="min-w-0 flex-1">
										<span class="block truncate text-sm font-medium hover:underline">{item.episode.title}</span>
										<span class="block truncate text-xs text-muted-foreground">
											{item.episode.podcast_title ?? ''}
											{#if item.episode.duration_seconds}
												· {formatDuration(item.episode.duration_seconds)}
											{/if}
										</span>
									</a>
								{:else}
									<span class="min-w-0 flex-1 truncate text-sm text-muted-foreground">#{item.episode_id}</span>
								{/if}
							</div>
							<div class="flex shrink-0 items-center gap-1">
								{#if item.episode}
									<Button size="icon-sm" variant="secondary" aria-label={t.common.play} onclick={() => item.episode && playEpisode(item.episode)}>
										<PlayIcon />
									</Button>
								{/if}
								<Button size="icon-sm" variant="ghost" aria-label={t.playlistPage.moveUp} disabled={index === 0} onclick={() => void move(index, -1)}>
									<ArrowUpIcon />
								</Button>
								<Button size="icon-sm" variant="ghost" aria-label={t.playlistPage.moveDown} disabled={index === items.length - 1} onclick={() => void move(index, 1)}>
									<ArrowDownIcon />
								</Button>
								<Button size="icon-sm" variant="ghost" aria-label={t.playlistPage.remove} onclick={() => void remove(item.episode_id)}>
									<Trash2Icon />
								</Button>
							</div>
						</Card.Content>
						</Card.Root>
						{#if index === items.length - 1 && drag.isDropGap(items.length)}
							<div class="pointer-events-none absolute inset-x-0 -bottom-1 z-10 h-0.5 rounded-full bg-primary" aria-hidden="true"></div>
						{/if}
					</div>
				{/each}
			</div>
		{/if}
	{/if}
</div>
