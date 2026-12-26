<script lang="ts">
	import { onMount } from 'svelte';
	import * as Card from '$lib/components/ui/card';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import * as Empty from '$lib/components/ui/empty';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, authStore, type QueueItemView, type QueueResponse } from '$lib/api/client.svelte';
	import { player, playEpisode } from '$lib/stores/player.svelte';
	import { formatDuration, formatHumanDuration } from '$lib/utils/format';
	import { DragReorder } from '$lib/utils/drag-reorder.svelte';
	import { onSync } from '$lib/realtime.svelte';
	import { toast } from 'svelte-sonner';
	import PlayIcon from '@lucide/svelte/icons/play';
	import Trash2Icon from '@lucide/svelte/icons/trash-2';
	import ArrowUpIcon from '@lucide/svelte/icons/arrow-up';
	import ArrowDownIcon from '@lucide/svelte/icons/arrow-down';
	import GripVerticalIcon from '@lucide/svelte/icons/grip-vertical';
	import ShuffleIcon from '@lucide/svelte/icons/shuffle';

	const t = $derived(messages());

	let items = $state<QueueItemView[]>([]);
	let totalRemaining = $state(0);
	let shuffling = $state(false);
	const drag = new DragReorder((from, to) => void reorder(from, to));

	async function load() {
		if (!authStore.token) return;
		const data = await apiRequest<QueueResponse>('/api/v1/queue');
		items = data.items;
		totalRemaining = data.total_remaining_seconds;
	}

	async function reorder(from: number, to: number) {
		if (from === to || from < 0 || to < 0 || from >= items.length || to >= items.length) return;
		const next = [...items];
		const [moved] = next.splice(from, 1);
		if (moved === undefined) return;
		next.splice(to, 0, moved);
		items = next;
		try {
			await apiRequest('/api/v1/queue/reorder', {
				method: 'PUT',
				body: JSON.stringify({ episode_ids: next.map((i) => i.episode.id) })
			});
		} catch (error) {
			toast.error(error instanceof ApiClientError ? translateError(error.code) : t.errors.NETWORK_ERROR);
			await load();
		}
	}

	function move(index: number, delta: number) {
		void reorder(index, index + delta);
	}

	async function saveOrder(next: QueueItemView[]) {
		const previous = items;
		items = next;
		try {
			await apiRequest('/api/v1/queue/reorder', {
				method: 'PUT',
				body: JSON.stringify({ episode_ids: next.map((item) => item.episode.id) })
			});
		} catch (error) {
			items = previous;
			toast.error(error instanceof ApiClientError ? translateError(error.code) : t.errors.NETWORK_ERROR);
			await load();
		}
	}

	async function shuffleQueue() {
		if (items.length < 2 || shuffling) return;
		shuffling = true;
		const next = [...items];
		for (let i = next.length - 1; i > 0; i--) {
			const j = Math.floor(Math.random() * (i + 1));
			const a = next[i];
			const b = next[j];
			if (a === undefined || b === undefined) continue;
			next[i] = b;
			next[j] = a;
		}
		if (
			next.every((item, index) => {
				const other = items[index];
				return other !== undefined && item.episode.id === other.episode.id;
			})
		) {
			const first = next.shift();
			if (first) next.push(first);
		}
		try {
			await saveOrder(next);
		} finally {
			shuffling = false;
		}
	}

	async function remove(episodeId: number) {
		await apiRequest(`/api/v1/queue/${episodeId}`, { method: 'DELETE' });
		await load();
	}

	async function clearQueue() {
		await apiRequest('/api/v1/queue', { method: 'DELETE' });
		await load();
	}

	onMount(() => {
		void load();
		return onSync((kind) => {
			if (kind === 'queue' || kind === 'progress') void load();
		});
	});
</script>

<div class="flex flex-col gap-6">
	<div class="flex flex-wrap items-end justify-between gap-4">
		<div class="flex flex-col gap-1">
			<h1 class="text-2xl font-semibold tracking-tight">{t.queue.title}</h1>
			<p class="text-sm text-muted-foreground">{t.queue.subtitle}</p>
		</div>

		<div class="flex items-center gap-2">
			<Badge variant="secondary" class="font-mono tabular-nums">
				{t.queue.remaining}: {formatHumanDuration(totalRemaining / Math.max(player.speed, 0.5))}
			</Badge>
			<Button
				size="sm"
				variant="outline"
				disabled={items.length < 2 || shuffling}
				onclick={() => void shuffleQueue()}
			>
				<ShuffleIcon data-icon="inline-start" />
				{t.queue.shuffle}
			</Button>
			<Button
				size="sm"
				variant={player.autoPlay ? 'default' : 'outline'}
				onclick={() => (player.autoPlay = !player.autoPlay)}
			>
				{t.queue.autoPlay}
			</Button>
			{#if items.length > 0}
				<Button size="sm" variant="ghost" onclick={clearQueue}>{t.queue.clear}</Button>
			{/if}
		</div>
	</div>

	{#if items.length === 0}
		<Empty.Root class="p-4">
			<Empty.Header>
				<Empty.Title>{t.queue.empty}</Empty.Title>
			</Empty.Header>
		</Empty.Root>
	{:else}
		<div class="flex flex-col gap-2">
			{#each items as item, idx (item.id)}
				<div class="relative">
					{#if drag.isDropGap(idx)}
						<div class="pointer-events-none absolute inset-x-0 -top-1 z-10 h-0.5 rounded-full bg-primary" aria-hidden="true"></div>
					{/if}
					<Card.Root
						class="py-3 transition-[background-color,border-color,box-shadow,opacity] duration-150 {drag.rowClass(idx)}"
						ondragstart={(event) => drag.start(event, idx)}
						ondragover={(event) => drag.over(event, idx)}
						ondrop={(event) => drag.drop(event, idx)}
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
							<span class="w-5 font-mono text-xs text-muted-foreground tabular-nums">{idx + 1}</span>
							{#if item.episode.image_url}
								<img
									src={item.episode.image_url}
									alt=""
									loading="lazy"
									decoding="async"
									draggable="false"
									class="size-10 shrink-0 rounded object-cover"
								/>
							{:else}
								<div class="size-10 shrink-0 rounded bg-secondary"></div>
							{/if}
							<div class="flex min-w-0 flex-col">
								<span class="truncate text-sm font-medium">{item.episode.title}</span>
								<span class="font-mono text-xs text-muted-foreground tabular-nums">
									{formatDuration(item.remaining_seconds)}
								</span>
							</div>
						</div>

						<div class="flex shrink-0 items-center gap-1">
							<Button size="icon-sm" variant="ghost" onclick={() => void move(idx, -1)} aria-label={t.queue.moveUp}>
								<ArrowUpIcon />
							</Button>
							<Button size="icon-sm" variant="ghost" onclick={() => void move(idx, 1)} aria-label={t.queue.moveDown}>
								<ArrowDownIcon />
							</Button>
							<Button size="icon-sm" variant="secondary" onclick={() => playEpisode(item.episode, item.playback_position_seconds)} aria-label={t.common.play}>
								<PlayIcon />
							</Button>
							<Button size="icon-sm" variant="ghost" onclick={() => void remove(item.episode.id)} aria-label={t.queue.remove}>
								<Trash2Icon />
							</Button>
						</div>
					</Card.Content>
					</Card.Root>
					{#if idx === items.length - 1 && drag.isDropGap(items.length)}
						<div class="pointer-events-none absolute inset-x-0 -bottom-1 z-10 h-0.5 rounded-full bg-primary" aria-hidden="true"></div>
					{/if}
				</div>
			{/each}
		</div>
	{/if}
</div>
