<script lang="ts">
	import { onMount } from 'svelte';
	import { page } from '$app/state';
	import { Button } from '$lib/components/ui/button';
	import { apiRequest, type SharedEpisode } from '$lib/api/client.svelte';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { formatDate, formatDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';

	const t = $derived(messages());
	const token = $derived(page.params.token ?? '');

	let shared = $state<SharedEpisode | null>(null);
	let loading = $state(true);
	let notFound = $state(false);
	let audioEl = $state<HTMLAudioElement | null>(null);
	const startAt = $derived.by(() => {
		const raw = page.url.searchParams.get('t');
		if (!raw) return 0;
		const seconds = Number(raw);
		return Number.isFinite(seconds) && seconds > 0 ? seconds : 0;
	});

	function handleAudioLoaded() {
		if (!audioEl || startAt <= 0) return;
		const limit = Number.isFinite(audioEl.duration) && audioEl.duration > 0 ? audioEl.duration : startAt;
		audioEl.currentTime = Math.min(startAt, limit);
	}

	onMount(async () => {
		try {
			shared = await apiRequest<SharedEpisode>(`/api/v1/shares/${encodeURIComponent(token)}`);
		} catch {
			notFound = true;
		} finally {
			loading = false;
		}
	});
</script>

<div class="mx-auto flex w-full max-w-2xl flex-col gap-6 py-6">
	{#if loading}
		<p class="text-sm text-muted-foreground">{t.common.loading}</p>
	{:else if notFound || !shared}
		<h1 class="text-xl font-semibold tracking-tight">{t.share.notFound}</h1>
		<Button href={withBase('/')} variant="outline" class="w-fit">{t.share.openInMion}</Button>
	{:else}
		<div class="flex flex-col gap-4 sm:flex-row">
			{#if shared.image_url}
				<img
					src={shared.image_url}
					alt=""
					class="size-36 shrink-0 rounded-xl object-cover"
				/>
			{/if}
			<div class="flex min-w-0 flex-col gap-1">
				<h1 class="text-2xl font-semibold tracking-tight">{shared.title}</h1>
				{#if shared.podcast_title}
					<p class="text-sm text-muted-foreground">{shared.podcast_title}</p>
				{/if}
				<div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
					{#if shared.duration_seconds}
						<span class="font-mono tabular-nums">{formatDuration(shared.duration_seconds)}</span>
					{/if}
					{#if shared.published_at}
						<span>
							{formatDate(new Date(shared.published_at * 1000).toISOString(), i18n.locale)}
						</span>
					{/if}
				</div>
			</div>
		</div>

		<audio
			bind:this={audioEl}
			controls
			preload="metadata"
			class="w-full"
			src={withBase(shared.media_path)}
			onloadedmetadata={handleAudioLoaded}
		></audio>

		{#if shared.description_plain}
			<p class="whitespace-pre-line text-sm text-muted-foreground">{shared.description_plain}</p>
		{/if}

		<Button href={withBase(`/episodes/${shared.episode_id}`)} variant="outline" class="w-fit">
			{t.share.openInMion}
		</Button>
	{/if}
</div>
