<script lang="ts">
	import * as DropdownMenu from '$lib/components/ui/dropdown-menu';
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import type { Episode } from '$lib/api/client.svelte';
	import { player, playEpisode } from '$lib/stores/player.svelte';
	import { isEpisodeOffline } from '$lib/offline/downloads.svelte';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';
	import { cn } from '$lib/utils';
	import PlayIcon from '@lucide/svelte/icons/play';
	import ListPlusIcon from '@lucide/svelte/icons/list-plus';
	import ListStartIcon from '@lucide/svelte/icons/list-start';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import HeartIcon from '@lucide/svelte/icons/heart';
	import MoreHorizontalIcon from '@lucide/svelte/icons/more-horizontal';
	import InfoIcon from '@lucide/svelte/icons/info';
	import HardDriveDownloadIcon from '@lucide/svelte/icons/hard-drive-download';
	import CheckIcon from '@lucide/svelte/icons/check';
	import ExternalLinkIcon from '@lucide/svelte/icons/external-link';
	import { openEpisodeInExternalPlayer } from '$lib/external-player';

	let {
		episode,
		selected,
		onToggleSelected,
		onEnqueue,
		onToggleFavorite,
		onToggleCompleted,
		onToggleOffline,
		onDownload
	}: {
		episode: Episode;
		selected: boolean;
		onToggleSelected: () => void;
		onEnqueue: (episodeId: number, mode: 'play_next' | 'append') => Promise<void>;
		onToggleFavorite: (episode: Episode) => Promise<void>;
		onToggleCompleted: (episode: Episode) => Promise<void>;
		onToggleOffline: (episode: Episode) => Promise<void>;
		onDownload: (episodeId: number) => Promise<void>;
	} = $props();

	const t = $derived(messages());

	async function openExternal(episodeId: number) {
		try {
			await openEpisodeInExternalPlayer(episodeId);
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}
</script>

<li class="flex items-center justify-between gap-4 py-3 transition-colors hover:bg-muted/40">
	<div class="flex min-w-0 items-center gap-3">
		<input
			type="checkbox"
			class="size-4 shrink-0 accent-primary"
			checked={selected}
			onchange={onToggleSelected}
			aria-label={`${t.episode.selectAll}: ${episode.title}`}
		/>
		<span
			class={cn(
				'size-2 shrink-0 rounded-full',
				player.current?.id === episode.id ? 'bg-primary' : 'bg-transparent'
			)}
			aria-hidden="true"
		></span>
		<div class="flex min-w-0 flex-col gap-0.5">
			<div class="flex min-w-0 items-center gap-1.5">
				<a href={withBase(`/episodes/${episode.id}`)} class="truncate text-sm font-medium hover:underline">
					{episode.title}
				</a>
				{#if episode.is_favorited}
					<HeartIcon
						class="size-3 shrink-0 fill-current text-muted-foreground"
						aria-label={t.podcasts.favorites}
					/>
				{/if}
				{#if isEpisodeOffline(episode.id)}
					<CheckIcon
						class="size-3 shrink-0 text-muted-foreground"
						aria-label={t.episode.savedOffline}
					/>
				{/if}
			</div>
			<div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
				{#if episode.published_at}
					<span class="tabular-nums">{formatDate(episode.published_at, i18n.locale)}</span>
				{/if}
				{#if episode.completed}
					<Badge variant="secondary" class="h-5 px-1.5 text-xs">
						{t.episode.statusCompleted}
					</Badge>
				{:else if episode.duration_seconds && (episode.position_seconds ?? 0) > 0}
					<span class="font-mono tabular-nums">
						{i18n.locale === 'ja'
							? `${t.episode.remainingPrefix} ${formatDuration(Math.max(0, episode.duration_seconds - (episode.position_seconds ?? 0)))}`
							: `${formatDuration(Math.max(0, episode.duration_seconds - (episode.position_seconds ?? 0)))} ${t.episode.remainingPrefix}`}
					</span>
				{:else if episode.duration_seconds}
					<span class="font-mono tabular-nums">
						{formatDuration(episode.duration_seconds)}
					</span>
				{/if}
			</div>
			{#if !episode.completed && episode.duration_seconds && (episode.position_seconds ?? 0) > 0}
				<div class="mt-1 h-0.5 w-32 overflow-hidden rounded-full bg-foreground/15">
					<div
						class="h-full bg-primary"
						style="width: {Math.min(100, ((episode.position_seconds ?? 0) / episode.duration_seconds) * 100)}%"
					></div>
				</div>
			{/if}
		</div>
	</div>

	<div class="flex shrink-0 items-center gap-1">
		<Button
			size="icon-sm"
			variant="ghost"
			onclick={() => playEpisode(episode)}
			aria-label={t.common.play}
		>
			<PlayIcon />
		</Button>
		<Button
			size="icon-sm"
			variant="ghost"
			onclick={() => void onEnqueue(episode.id, 'append')}
			aria-label={t.home.addToQueue}
			title={t.home.addToQueue}
		>
			<ListPlusIcon />
		</Button>
		<DropdownMenu.Root>
			<DropdownMenu.Trigger>
				{#snippet child({ props })}
					<Button
						{...props}
						size="icon-sm"
						variant="ghost"
						aria-label={t.episode.moreActions}
					>
						<MoreHorizontalIcon />
					</Button>
				{/snippet}
			</DropdownMenu.Trigger>
			<DropdownMenu.Content align="end" class="w-44">
				<DropdownMenu.Group>
					<DropdownMenu.Item onSelect={() => void onEnqueue(episode.id, 'play_next')}>
						<ListStartIcon />
						{t.home.playNext}
					</DropdownMenu.Item>
					<DropdownMenu.Item onSelect={() => void onToggleFavorite(episode)}>
						<HeartIcon class={episode.is_favorited ? 'fill-current' : ''} />
						{episode.is_favorited ? t.podcasts.unfavorite : t.podcasts.favorite}
					</DropdownMenu.Item>
					<DropdownMenu.Item onSelect={() => void onToggleCompleted(episode)}>
						<CheckIcon />
						{episode.completed ? t.episode.markUnplayed : t.episode.markCompleted}
					</DropdownMenu.Item>
					<DropdownMenu.Item onSelect={() => void onToggleOffline(episode)}>
						{#if isEpisodeOffline(episode.id)}
							<CheckIcon />
							{t.episode.removeOffline}
						{:else}
							<HardDriveDownloadIcon />
							{t.episode.saveOffline}
						{/if}
					</DropdownMenu.Item>
					<DropdownMenu.Item onSelect={() => void onDownload(episode.id)}>
						<DownloadIcon />
						{t.home.download}
					</DropdownMenu.Item>
					<DropdownMenu.Item onSelect={() => void openExternal(episode.id)}>
						<ExternalLinkIcon />
						{t.episode.openExternal}
					</DropdownMenu.Item>
					<DropdownMenu.Item>
						{#snippet child({ props })}
							<a {...props} href={withBase(`/episodes/${episode.id}`)}>
								<InfoIcon />
								{t.episode.viewDetails}
							</a>
						{/snippet}
					</DropdownMenu.Item>
				</DropdownMenu.Group>
			</DropdownMenu.Content>
		</DropdownMenu.Root>
	</div>
</li>
