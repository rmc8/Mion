<script lang="ts">
	import { onMount } from 'svelte';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import * as Empty from '$lib/components/ui/empty';
	import { apiRequest, authStore, type InboxResponse, type Episode } from '$lib/api/client.svelte';
	import { messages } from '$lib/i18n/index.svelte';
	import { broadcastSync, onSync } from '$lib/realtime.svelte';
	import { playEpisode } from '$lib/stores/player.svelte';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import { i18n } from '$lib/i18n/index.svelte';
	import { withBase } from '$lib/api/base';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ArchiveIcon from '@lucide/svelte/icons/archive';
	import RestoreIcon from '@lucide/svelte/icons/rotate-ccw';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';

	const t = $derived(messages());
	let view = $state<'inbox' | 'archived' | 'followed'>('inbox');
	let items = $state.raw<(Episode & { archived_at?: number | null })[]>([]);
	let total = $state(0);
	let loading = $state(true);

	async function load() {
		if (!authStore.token) {
			loading = false;
			return;
		}
		loading = true;
		try {
			const res = await apiRequest<InboxResponse>(`/api/v1/inbox?view=${view}&limit=100`);
			items = res.items;
			total = res.total;
		} catch {
			items = [];
			total = 0;
		} finally {
			loading = false;
		}
	}

	function setView(next: 'inbox' | 'archived' | 'followed') {
		view = next;
		void load();
	}

	async function archive(episodeId: number, archived: boolean) {
		try {
			await apiRequest(archived ? '/api/v1/inbox/archive' : '/api/v1/inbox/unarchive', {
				method: 'POST',
				body: JSON.stringify({ episode_ids: [episodeId] })
			});
			items = items.filter((item) => item.id !== episodeId);
			total = Math.max(0, total - 1);
			broadcastSync('inbox');
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}

	async function queue(episodeId: number) {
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

	async function markPlayed(episodeId: number) {
		try {
			await apiRequest('/api/v1/library/bulk', {
				method: 'POST',
				body: JSON.stringify({ action: 'mark_played', episode_ids: [episodeId] })
			});
			items = items.filter((item) => item.id !== episodeId);
			total = Math.max(0, total - 1);
			broadcastSync('inbox');
			broadcastSync('progress');
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}

	onMount(() => {
		void load();
		return onSync((kind) => {
			if (kind === 'inbox' || kind === 'progress') void load();
		});
	});
</script>

<div class="flex flex-col gap-6">
	<header class="flex flex-wrap items-end justify-between gap-4">
		<div class="flex flex-col gap-1">
			<h1 class="text-2xl font-semibold tracking-tight">{t.inbox.title}</h1>
			<p class="text-sm text-muted-foreground">{t.inbox.subtitle}</p>
		</div>
		<div class="flex items-center gap-2">
			<Button size="sm" variant={view === 'inbox' ? 'default' : 'outline'} onclick={() => setView('inbox')}>
				{t.inbox.inboxView}
			</Button>
			<Button size="sm" variant={view === 'archived' ? 'default' : 'outline'} onclick={() => setView('archived')}>
				{t.inbox.archived}
			</Button>
			<Button size="sm" variant={view === 'followed' ? 'default' : 'outline'} onclick={() => setView('followed')}>
				{t.inbox.followedView}
			</Button>
		</div>
	</header>

	{#if loading}
		<p class="text-sm text-muted-foreground">{t.common.loading}</p>
	{:else if items.length === 0}
		<Empty.Root class="border-0 p-4">
			<Empty.Header>
				<Empty.Title>{view === 'archived' ? t.inbox.archivedEmpty : t.inbox.empty}</Empty.Title>
			</Empty.Header>
			{#if view !== 'archived'}
				<Empty.Content>
					<Button href={withBase('/discover')} size="sm" variant="outline">{t.nav.discover}</Button>
				</Empty.Content>
			{/if}
		</Empty.Root>
	{:else}
		<p class="text-sm text-muted-foreground">{total} {t.common.episodes}</p>
		<div class="flex flex-col divide-y divide-border border-y border-border">
			{#each items as episode (episode.id)}
				<div class="flex items-center justify-between gap-4 py-3">
					<div class="flex min-w-0 items-center gap-3">
						<a href={withBase(`/episodes/${episode.id}`)} class="shrink-0 hover:opacity-85">
							{#if episode.image_url}
								<img src={episode.image_url} alt="" loading="lazy" decoding="async" class="size-12 rounded-md object-cover" />
							{:else}
								<div class="size-12 rounded-md bg-secondary"></div>
							{/if}
						</a>
						<div class="flex min-w-0 flex-col gap-0.5">
							<a href={withBase(`/episodes/${episode.id}`)} class="truncate text-sm font-medium hover:underline">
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
									<Badge variant="secondary" class="font-mono tabular-nums">
										{formatDuration(episode.duration_seconds)}
									</Badge>
								{/if}
							</div>
						</div>
					</div>
					<div class="flex shrink-0 items-center gap-1">
						<Button size="icon-sm" variant="secondary" aria-label={t.common.play} onclick={() => playEpisode(episode)}>
							<PlayIcon />
						</Button>
						<Button
							size="icon-sm"
							variant="ghost"
							aria-label={t.home.addToQueue}
							title={t.home.addToQueue}
							onclick={() => void queue(episode.id)}
						>
							<ListPlusIcon />
						</Button>
						{#if view === 'inbox'}
							<Button size="icon-sm" variant="ghost" aria-label={t.inbox.markPlayed} onclick={() => void markPlayed(episode.id)}>
								<CheckIcon />
							</Button>
							<Button size="icon-sm" variant="ghost" aria-label={t.inbox.archive} onclick={() => void archive(episode.id, true)}>
								<ArchiveIcon />
							</Button>
						{:else}
							<Button size="icon-sm" variant="ghost" aria-label={t.inbox.unarchive} onclick={() => void archive(episode.id, false)}>
								<RestoreIcon />
							</Button>
						{/if}
					</div>
				</div>
			{/each}
		</div>
	{/if}
</div>
