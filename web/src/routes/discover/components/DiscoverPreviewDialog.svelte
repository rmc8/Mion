<script lang="ts">
	import type { PodcastPreviewResponse } from '$lib/api/client.svelte';
	import { withBase } from '$lib/api/base';
	import { Button } from '$lib/components/ui/button';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import LockIcon from '@lucide/svelte/icons/lock';

	interface PreviewSeed {
		title: string;
		author: string | null;
		image_url: string | null;
		rss_url: string;
	}

	let {
		open = $bindable(),
		previewData,
		previewSeed,
		previewSubscribedId,
		previewLoading,
		previewError,
		onSubscribe,
		onUnsubscribe
	}: {
		open: boolean;
		previewData: PodcastPreviewResponse | null;
		previewSeed: PreviewSeed | null;
		previewSubscribedId: number | null;
		previewLoading: boolean;
		previewError: string | null;
		onSubscribe: (rssUrl: string) => void | Promise<void>;
		onUnsubscribe: (rssUrl: string) => void | Promise<void>;
	} = $props();

	const t = $derived(messages());
</script>

<Dialog.Root bind:open>
	<Dialog.Content class="max-h-[85vh] overflow-y-auto sm:max-w-2xl">
		<Dialog.Header>
			<div class="flex items-start gap-4">
				{#if previewData?.image_url ?? previewSeed?.image_url}
					<img
						src={previewData?.image_url ?? previewSeed?.image_url}
						alt=""
						loading="lazy"
						decoding="async"
						class="size-20 shrink-0 rounded-md object-cover"
					/>
				{:else}
					<div class="size-20 shrink-0 rounded-md bg-secondary"></div>
				{/if}
				<div class="flex min-w-0 flex-1 flex-col gap-1">
					<Dialog.Title class="leading-snug">
						{previewData?.title ?? previewSeed?.title ?? ''}
					</Dialog.Title>
					<Dialog.Description>
						{previewData?.author ?? previewSeed?.author ?? ''}
						{#if previewData}
							· {i18n.locale === 'ja'
								? `${previewData.episode_count}${t.common.episodes}`
								: `${previewData.episode_count} ${t.common.episodes}`}
						{/if}
					</Dialog.Description>
					{#if previewSeed}
						<div class="flex items-center gap-2 pt-1">
							{#if previewSubscribedId}
								<Button size="sm" variant="secondary" href={withBase(`/podcasts/${previewSubscribedId}`)}>
									{t.podcasts.openShowPage}
								</Button>
								<Button
									size="sm"
									variant="ghost"
									onclick={() => previewSeed && void onUnsubscribe(previewData?.rss_url ?? previewSeed.rss_url)}
								>
									{t.podcasts.unsubscribe}
								</Button>
							{:else}
								<Button
									size="sm"
									onclick={() => previewSeed && void onSubscribe(previewData?.rss_url ?? previewSeed.rss_url)}
								>
									<PlusIcon data-icon="inline-start" />
									{t.podcasts.addButton}
								</Button>
								{#if previewData?.https_url}
									<Button
										size="sm"
										variant="outline"
										onclick={() => previewData?.https_url && void onSubscribe(previewData.https_url)}
									>
										<LockIcon data-icon="inline-start" />
										{t.podcasts.subscribeHttps}
									</Button>
								{/if}
							{/if}
						</div>
					{/if}
				</div>
			</div>
		</Dialog.Header>

		{#if previewLoading}
			<div class="flex flex-col gap-3 pt-2">
				<Skeleton class="h-4 w-full" />
				<Skeleton class="h-4 w-5/6" />
				<Skeleton class="h-4 w-3/4" />
				<div class="flex flex-col divide-y divide-border border-y border-border pt-2">
					{#each [0, 1, 2] as row (row)}
						<div class="flex items-center justify-between py-2.5">
							<Skeleton class="h-4 w-2/3" />
							<Skeleton class="h-3 w-12" />
						</div>
					{/each}
				</div>
			</div>
		{:else if previewError}
			<p class="text-sm text-destructive">{previewError}</p>
		{:else if previewData}
			<div class="flex flex-col gap-5 pt-2">
				{#if previewData.description_plain}
					<p class="whitespace-pre-wrap text-sm leading-relaxed text-muted-foreground">
						{previewData.description_plain}
					</p>
				{/if}

				{#if previewData.episodes.length > 0}
					<div class="flex flex-col gap-2">
						<h3 class="text-xs font-medium text-muted-foreground">
							{t.podcasts.previewRecentEpisodes}
						</h3>
						<ul class="divide-y divide-border border-y border-border">
							{#each previewData.episodes as ep, i (i)}
								<li class="flex items-center justify-between gap-4 py-2.5 text-sm">
									<span class="min-w-0 truncate">{ep.title}</span>
									<div class="flex shrink-0 items-center gap-2 text-xs text-muted-foreground">
										{#if ep.published_at}
											<span class="tabular-nums">{formatDate(ep.published_at, i18n.locale)}</span>
										{/if}
										{#if ep.duration_seconds}
											<span class="font-mono tabular-nums">{formatDuration(ep.duration_seconds)}</span>
										{/if}
									</div>
								</li>
							{/each}
						</ul>
					</div>
				{/if}
			</div>
		{/if}
	</Dialog.Content>
</Dialog.Root>
