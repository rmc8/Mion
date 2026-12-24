<script lang="ts">
	import { Button } from '$lib/components/ui/button';
	import { messages } from '$lib/i18n/index.svelte';
	import type { PodcastSearchResult } from '$lib/api/client.svelte';
	import PlusIcon from '@lucide/svelte/icons/plus';

	let {
		item,
		subscribed,
		onPreview,
		onSubscribe,
		onUnsubscribe
	}: {
		item: PodcastSearchResult;
		subscribed: boolean;
		onPreview: (item: {
			title: string;
			author: string | null;
			image_url: string | null;
			rss_url: string;
		}) => void;
		onSubscribe: (url: string) => void;
		onUnsubscribe: (url: string) => void;
	} = $props();

	const t = $derived(messages());
</script>

<li class="flex items-center justify-between gap-4 py-3">
	<button
		type="button"
		onclick={() =>
			onPreview({
				title: item.title,
				author: item.author,
				image_url: item.image_url,
				rss_url: item.rss_url
			})}
		class="flex min-w-0 flex-1 items-center gap-3 text-start hover:opacity-85"
	>
		{#if item.image_url}
			<img
				src={item.image_url}
				alt=""
				loading="lazy"
				decoding="async"
				class="size-12 shrink-0 rounded-md object-cover"
			/>
		{:else}
			<div class="size-12 shrink-0 rounded-md bg-secondary"></div>
		{/if}
		<div class="flex min-w-0 flex-col gap-0.5">
			<span class="truncate text-sm font-medium">{item.title}</span>
			<span class="truncate text-xs text-muted-foreground">
				{item.author ?? item.rss_url}
				{#if item.genre} · {item.genre}{/if}
			</span>
		</div>
	</button>
	{#if subscribed}
		<Button
			size="sm"
			variant="secondary"
			class="min-w-20"
			onclick={() => onUnsubscribe(item.rss_url)}
			title={t.podcasts.unsubscribe}
		>
			{t.podcasts.unsubscribe}
		</Button>
	{:else}
		<Button
			size="sm"
			variant="outline"
			class="min-w-20"
			onclick={() => onSubscribe(item.rss_url)}
		>
			<PlusIcon data-icon="inline-start" />
			{t.podcasts.addButton}
		</Button>
	{/if}
</li>
