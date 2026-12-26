<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import * as Empty from '$lib/components/ui/empty';
	import {
		apiRequest,
		authStore,
		type Episode,
		type SmartPlaylist,
		type SmartPlaylistEpisodesResponse
	} from '$lib/api/client.svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import { playEpisode } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import { broadcastSync } from '$lib/realtime.svelte';
	import ArrowLeftIcon from '@lucide/svelte/icons/arrow-left';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ListStartIcon from '@lucide/svelte/icons/list-start';

	const t = $derived(messages());
	const smartId = $derived(Number(page.params.id));

	let playlist = $state<SmartPlaylist | null>(null);
	let episodes = $state.raw<Episode[]>([]);
	let total = $state(0);
	let loading = $state(true);
	let failed = $state(false);

	async function load() {
		if (!authStore.token || !Number.isFinite(smartId)) {
			loading = false;
			return;
		}
		loading = true;
		failed = false;
		try {
			const [detail, result] = await Promise.all([
				apiRequest<SmartPlaylist>(`/api/v1/smart-playlists/${smartId}`),
				apiRequest<SmartPlaylistEpisodesResponse>(
					`/api/v1/smart-playlists/${smartId}/episodes?limit=200`
				)
			]);
			playlist = detail;
			episodes = result.items;
			total = result.total;
		} catch {
			failed = true;
		} finally {
			loading = false;
		}
	}

	async function enqueueAll() {
		await apiRequest(`/api/v1/smart-playlists/${smartId}/queue`, {
			method: 'POST',
			body: JSON.stringify({ mode: 'append' })
		});
		broadcastSync('queue');
	}

	onMount(() => {
		void load();
	});
</script>

<div class="flex flex-col gap-6">
	<a href={withBase('/playlists')} class="inline-flex w-fit items-center gap-1.5 text-sm text-muted-foreground hover:text-foreground">
		<ArrowLeftIcon class="size-4" />
		{t.playlists.title}
	</a>

	{#if loading}
		<p class="text-sm text-muted-foreground">{t.common.loading}</p>
	{:else if failed || !playlist}
		<p class="text-sm text-destructive">{t.errors.NETWORK_ERROR}</p>
	{:else}
		<header class="flex flex-wrap items-end justify-between gap-4">
			<div class="flex flex-col gap-1">
				<h1 class="text-2xl font-semibold tracking-tight">{playlist.name}</h1>
				<p class="text-sm text-muted-foreground">{total} {t.common.episodes}</p>
			</div>
			<Button size="sm" variant="secondary" onclick={() => void enqueueAll()}>
				<ListStartIcon data-icon="inline-start" />
				{t.playlists.enqueueAll}
			</Button>
		</header>

		{#if episodes.length === 0}
			<Empty.Root class="p-4">
				<Empty.Header>
					<Empty.Title>{t.podcasts.noMatchingEpisodes}</Empty.Title>
				</Empty.Header>
			</Empty.Root>
		{:else}
			<div class="flex flex-col divide-y divide-border border-y border-border">
				{#each episodes as episode (episode.id)}
					<div class="flex items-center justify-between gap-4 py-3">
						<div class="flex min-w-0 items-center gap-3">
							<a href={withBase(`/episodes/${episode.id}`)} class="shrink-0 hover:opacity-85">
								{#if episode.image_url}
									<img
										src={episode.image_url}
										alt=""
										loading="lazy"
										decoding="async"
										class="size-12 rounded-md object-cover"
									/>
								{:else}
									<div class="size-12 rounded-md bg-secondary"></div>
								{/if}
							</a>
							<div class="flex min-w-0 flex-col gap-0.5">
								<a
									href={withBase(`/episodes/${episode.id}`)}
									class="truncate text-sm font-medium hover:underline"
								>
									{episode.title}
								</a>
								<div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
									{#if episode.podcast_title}
										<span class="truncate">{episode.podcast_title}</span>
									{/if}
									{#if episode.duration_seconds}
										<span class="font-mono tabular-nums">{formatDuration(episode.duration_seconds)}</span>
									{/if}
									{#if episode.completed}
										<Badge variant="secondary">{t.episode.statusCompleted}</Badge>
									{/if}
								</div>
							</div>
						</div>
						<Button
							size="icon-sm"
							variant="secondary"
							aria-label={t.common.play}
							onclick={() => playEpisode(episode)}
						>
							<PlayIcon />
						</Button>
					</div>
				{/each}
			</div>
		{/if}
	{/if}
</div>
