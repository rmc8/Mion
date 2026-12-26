<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import * as Empty from '$lib/components/ui/empty';
	import { apiRequest, type Episode } from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { broadcastSync } from '$lib/realtime.svelte';
	import { playEpisode } from '$lib/stores/player.svelte';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';

	let { feed, loading }: { feed: Episode[]; loading: boolean } = $props();
	const t = $derived(messages());

	async function queueEpisode(episodeId: number) {
		try {
			await apiRequest('/api/v1/queue', {
				method: 'POST',
				body: JSON.stringify({ episode_id: episodeId, mode: 'append' })
			});
			broadcastSync('queue');
			toast(t.bookmarks.queued);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}
</script>

<section class="flex flex-col gap-3">
	<h2 class="text-lg font-semibold tracking-tight">{t.hosts.feedTitle}</h2>
	{#if loading}
		<p class="text-sm text-muted-foreground">{t.common.loading}</p>
	{:else if feed.length === 0}
		<Empty.Root class="border-0 p-4">
			<Empty.Header>
				<Empty.Title>{t.hosts.feedEmpty}</Empty.Title>
			</Empty.Header>
		</Empty.Root>
	{:else}
		<ul class="divide-y divide-border border-y border-border">
			{#each feed as episode (episode.id)}
				<li class="flex items-center justify-between gap-4 py-3">
					<div class="flex min-w-0 items-center gap-3">
						<a href={withBase(`/episodes/${episode.id}`)} class="shrink-0 hover:opacity-85">
							{#if episode.image_url}
								<img
									src={episode.image_url}
									alt=""
									loading="lazy"
									decoding="async"
									class="size-10 rounded-md object-cover"
								/>
							{:else}
								<div class="size-10 rounded-md bg-secondary"></div>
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
								{#if episode.published_at}
									<span class="tabular-nums">{formatDate(episode.published_at, i18n.locale)}</span>
								{/if}
								{#if episode.duration_seconds}
									<span class="font-mono tabular-nums">{formatDuration(episode.duration_seconds)}</span>
								{/if}
							</div>
						</div>
					</div>
					<div class="flex shrink-0 items-center gap-1">
						<Button
							size="icon-sm"
							variant="secondary"
							aria-label={t.common.play}
							onclick={() => playEpisode(episode)}
						>
							<PlayIcon />
						</Button>
						<Button
							size="icon-sm"
							variant="ghost"
							aria-label={t.home.addToQueue}
							title={t.home.addToQueue}
							onclick={() => void queueEpisode(episode.id)}
						>
							<ListPlusIcon />
						</Button>
					</div>
				</li>
			{/each}
		</ul>
	{/if}
</section>
