<script lang="ts">
	import { onMount } from 'svelte';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import * as Empty from '$lib/components/ui/empty';
	import { apiRequest, authStore, type HistoryItem, type HistoryResponse } from '$lib/api/client.svelte';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { formatHumanDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';

	const PAGE_SIZE = 50;

	const t = $derived(messages());
	const intlLocale = $derived(
		i18n.locale === 'ja'
			? 'ja-JP'
			: i18n.locale === 'zh-Hans'
				? 'zh-CN'
				: i18n.locale === 'zh-Hant'
					? 'zh-TW'
					: i18n.locale
	);

	let items = $state<HistoryItem[]>([]);
	let total = $state(0);
	let loading = $state(true);
	let loadingMore = $state(false);
	let loadError = $state(false);
	let sentinel = $state<HTMLDivElement | null>(null);
	let sentinelObserver: IntersectionObserver | null = null;

	async function load(reset = true) {
		if (!authStore.token) {
			loading = false;
			return;
		}
		if (reset) loading = true;
		else loadingMore = true;
		loadError = false;
		try {
			const offset = reset ? 0 : items.length;
			const res = await apiRequest<HistoryResponse>(
				`/api/v1/history?limit=${PAGE_SIZE}&offset=${offset}`
			);
			items = reset ? res.items : [...items, ...res.items];
			total = res.total;
		} catch {
			loadError = true;
			if (reset) {
				items = [];
				total = 0;
			}
		} finally {
			loading = false;
			loadingMore = false;
		}
	}

	$effect(() => {
		const target = sentinel;
		const loadedCount = items.length;
		const totalCount = total;
		if (
			!target ||
			typeof IntersectionObserver === 'undefined' ||
			loading ||
			loadingMore ||
			loadError ||
			loadedCount >= totalCount
		) {
			return;
		}
		sentinelObserver?.disconnect();
		sentinelObserver = new IntersectionObserver(
			(entries) => {
				if (entries.some((entry) => entry.isIntersecting)) {
					sentinelObserver?.disconnect();
					void load(false);
				}
			},
			{ rootMargin: '300px 0px' }
		);
		sentinelObserver.observe(target);
		return () => sentinelObserver?.disconnect();
	});

	function formatListened(seconds: number): string {
		return new Intl.DateTimeFormat(intlLocale, {
			dateStyle: 'medium',
			timeStyle: 'short'
		}).format(new Date(seconds * 1000));
	}

	function localDateKey(date: Date): string {
		return `${date.getFullYear()}-${String(date.getMonth() + 1).padStart(2, '0')}-${String(date.getDate()).padStart(2, '0')}`;
	}

	function formatDayLabel(date: Date): string {
		const now = new Date();
		const todayKey = localDateKey(now);
		const yesterday = new Date(now);
		yesterday.setDate(now.getDate() - 1);
		const key = localDateKey(date);
		if (key === todayKey || key === localDateKey(yesterday)) {
			const rtf = new Intl.RelativeTimeFormat(intlLocale, { numeric: 'auto' });
			return rtf.format(key === todayKey ? 0 : -1, 'day');
		}
		return new Intl.DateTimeFormat(intlLocale, {
			year: 'numeric',
			month: 'long',
			day: 'numeric',
			weekday: 'short'
		}).format(date);
	}

	const groupedItems = $derived.by(() => {
		const groups: { key: string; label: string; items: HistoryItem[] }[] = [];
		for (const item of items) {
			const date = new Date(item.listened_at * 1000);
			const key = localDateKey(date);
			let group = groups.at(-1);
			if (!group || group.key !== key) {
				group = { key, label: formatDayLabel(date), items: [] };
				groups.push(group);
			}
			group.items.push(item);
		}
		return groups;
	});

	onMount(() => {
		void load();
	});
</script>

<div class="flex flex-col gap-6">
	<header class="flex flex-col gap-1">
		<h1 class="text-2xl font-semibold tracking-tight">{t.nav.history}</h1>
		<p class="text-sm text-muted-foreground">{t.history.subtitle}</p>
	</header>

	{#if loading}
		<p class="text-sm text-muted-foreground">{t.common.loading}</p>
	{:else if items.length === 0}
		<Empty.Root class="p-4">
			<Empty.Header>
				<Empty.Title>{t.history.empty}</Empty.Title>
			</Empty.Header>
		</Empty.Root>
	{:else}
		<p class="text-sm text-muted-foreground">{total} {t.common.episodes}</p>
		<div class="flex flex-col gap-6">
			{#each groupedItems as group (group.key)}
				<section class="flex flex-col gap-2">
					<h2 class="text-xs font-medium text-muted-foreground">{group.label}</h2>
					<div class="flex flex-col divide-y divide-border border-y border-border">
						{#each group.items as item (item.id)}
							<div class="flex items-center justify-between gap-4 py-3">
								<div class="flex min-w-0 items-center gap-3">
									<a href={withBase(`/episodes/${item.episode_id}`)} class="shrink-0 hover:opacity-85">
										{#if item.image_url}
											<img
												src={item.image_url}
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
											href={withBase(`/episodes/${item.episode_id}`)}
											class="truncate text-sm font-medium hover:underline"
										>
											{item.episode_title ?? `#${item.episode_id}`}
										</a>
										<div class="flex flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
											{#if item.podcast_title}
												<a
													href={withBase(`/podcasts/${item.podcast_id}`)}
													class="truncate hover:underline"
												>
													{item.podcast_title}
												</a>
											{/if}
											<span class="tabular-nums">{formatListened(item.listened_at)}</span>
											<Badge variant="secondary" class="font-mono tabular-nums">
												{formatHumanDuration(item.delta_seconds)}
											</Badge>
											{#if item.client}
												<span class="truncate">{item.client}</span>
											{/if}
										</div>
									</div>
								</div>
							</div>
						{/each}
					</div>
				</section>
			{/each}
		</div>

		{#if items.length < total}
			<div bind:this={sentinel} class="h-px" aria-hidden="true"></div>
			<Button
				size="sm"
				variant="outline"
				class="w-fit"
				disabled={loadingMore}
				onclick={() => void load(false)}
			>
				{loadingMore ? t.common.loading : t.history.loadMore}
			</Button>
		{/if}
	{/if}
</div>
