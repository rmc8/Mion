<script lang="ts">
	import * as Select from '$lib/components/ui/select';
	import { Button } from '$lib/components/ui/button';
	import { Badge } from '$lib/components/ui/badge';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		type PodcastChartItem,
		type PodcastChartsResponse
	} from '$lib/api/client.svelte';
	import PlusIcon from '@lucide/svelte/icons/plus';
	import CountryPicker from './CountryPicker.svelte';

	interface PreviewSeed {
		title: string;
		author: string | null;
		image_url: string | null;
		rss_url: string;
	}

	let {
		country,
		onCountryChange,
		subscribedUrls,
		onSubscribe,
		onUnsubscribe,
		onPreview
	}: {
		country: string;
		onCountryChange: (code: string) => void;
		subscribedUrls: Set<string>;
		onSubscribe: (url: string) => void;
		onUnsubscribe: (url: string) => void;
		onPreview: (item: PreviewSeed) => void;
	} = $props();

	const t = $derived(messages());
	const CHART_GENRES = [
		{ id: '1301', ja: 'アート', en: 'Arts' },
		{ id: '1321', ja: 'ビジネス', en: 'Business' },
		{ id: '1303', ja: 'コメディ', en: 'Comedy' },
		{ id: '1304', ja: '教育', en: 'Education' },
		{ id: '1483', ja: 'フィクション', en: 'Fiction' },
		{ id: '1511', ja: '政治', en: 'Government' },
		{ id: '1512', ja: '健康・フィットネス', en: 'Health & Fitness' },
		{ id: '1487', ja: '歴史', en: 'History' },
		{ id: '1305', ja: 'キッズ・ファミリー', en: 'Kids & Family' },
		{ id: '1302', ja: 'レジャー', en: 'Leisure' },
		{ id: '1310', ja: '音楽', en: 'Music' },
		{ id: '1489', ja: 'ニュース', en: 'News' },
		{ id: '1314', ja: '宗教・スピリチュアル', en: 'Religion & Spirituality' },
		{ id: '1533', ja: '科学', en: 'Science' },
		{ id: '1324', ja: '社会・文化', en: 'Society & Culture' },
		{ id: '1545', ja: 'スポーツ', en: 'Sports' },
		{ id: '1318', ja: 'テクノロジー', en: 'Technology' },
		{ id: '1488', ja: '実録犯罪', en: 'True Crime' },
		{ id: '1309', ja: 'TV・映画', en: 'TV & Film' }
	];
	const CHART_LIMITS = ['20', '50', '100'];

	let charts = $state<PodcastChartItem[]>([]);
	let chartsLoading = $state(false);
	let chartsKey = $state<string | null>(null);
	let chartsError = $state<string | null>(null);
	let chartGenre = $state('all');
	let chartLimit = $state('20');

	const genreOptions = $derived([
		{ value: 'all', label: t.podcasts.allGenres },
		...CHART_GENRES.map((g) => ({ value: g.id, label: i18n.locale === 'ja' ? g.ja : g.en }))
	]);
	const selectedGenreLabel = $derived(
		genreOptions.find((g) => g.value === chartGenre)?.label ?? t.podcasts.allGenres
	);

	function currentChartsKey(targetCountry = country, genre = chartGenre, limit = chartLimit): string {
		return `${targetCountry}:${genre}:${limit}`;
	}

	async function loadCharts(targetCountry = country, genre = chartGenre, limit = chartLimit) {
		chartsError = null;
		chartsLoading = true;
		try {
			const params = new URLSearchParams({
				country: targetCountry,
				limit
			});
			if (genre !== 'all') {
				params.set('genre', genre);
			}
			const res = await apiRequest<PodcastChartsResponse>(`/api/v1/podcasts/top?${params.toString()}`);
			charts = res.results;
			chartsKey = currentChartsKey(targetCountry, genre, limit);
		} catch (err) {
			chartsError = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			charts = [];
		} finally {
			chartsLoading = false;
		}
	}

	$effect(() => {
		if (chartsKey !== currentChartsKey()) {
			void loadCharts();
		}
	});
</script>

<div class="flex flex-col gap-4">
	<div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
		<p class="text-sm text-muted-foreground">{t.podcasts.chartsSubtitle}</p>
		<div class="flex flex-wrap items-center gap-2">
			<div class="w-full sm:w-52">
				<CountryPicker {country} onSelect={onCountryChange} />
			</div>
			<Select.Root
				type="single"
				value={chartGenre}
				onValueChange={(value) => {
					chartGenre = value;
					void loadCharts(country, value, chartLimit);
				}}
			>
				<Select.Trigger class="w-full sm:w-44" aria-label={t.podcasts.genreLabel}>
					{selectedGenreLabel}
				</Select.Trigger>
				<Select.Content>
					<Select.Group>
						{#each genreOptions as opt (opt.value)}
							<Select.Item value={opt.value} label={opt.label} />
						{/each}
					</Select.Group>
				</Select.Content>
			</Select.Root>
			<Select.Root
				type="single"
				value={chartLimit}
				onValueChange={(value) => {
					chartLimit = value;
					void loadCharts(country, chartGenre, value);
				}}
			>
				<Select.Trigger class="w-24" aria-label={t.podcasts.limitLabel}>
					Top {chartLimit}
				</Select.Trigger>
				<Select.Content>
					<Select.Group>
						{#each CHART_LIMITS as lim (lim)}
							<Select.Item value={lim} label={`Top ${lim}`} />
						{/each}
					</Select.Group>
				</Select.Content>
			</Select.Root>
		</div>
	</div>

	{#if chartsError}
		<p class="text-sm text-destructive">{chartsError}</p>
	{/if}

	{#if chartsLoading}
		<div class="flex flex-col divide-y divide-border border-y border-border">
			{#each [0, 1, 2, 3, 4] as row (row)}
				<div class="flex items-center gap-3 py-3">
					<Skeleton class="h-4 w-6" />
					<Skeleton class="size-12 rounded-md" />
					<div class="flex flex-1 flex-col gap-2">
						<Skeleton class="h-4 w-48" />
						<Skeleton class="h-3 w-32" />
					</div>
				</div>
			{/each}
		</div>
	{:else if charts.length === 0 && !chartsError}
		<p class="border-t border-border py-8 text-sm text-muted-foreground">{t.podcasts.chartsEmpty}</p>
	{:else if charts.length > 0}
		<ul class="divide-y divide-border border-y border-border">
			{#each charts as item (item.id)}
				<li class="flex items-center justify-between gap-4 py-3">
					<div class="flex min-w-0 flex-1 items-center gap-3">
						<span class="w-6 shrink-0 text-end font-mono text-xs text-muted-foreground tabular-nums">
							{item.rank}
						</span>
						{#if item.rss_url}
							<button
								type="button"
								onclick={() =>
									item.rss_url &&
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
										{item.author ?? ''}
										{#if item.genre} · {item.genre}{/if}
									</span>
								</div>
							</button>
						{:else}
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
									{item.author ?? ''}
									{#if item.genre} · {item.genre}{/if}
								</span>
							</div>
						{/if}
					</div>
					{#if item.rss_url && subscribedUrls.has(item.rss_url)}
						<Button
							size="sm"
							variant="secondary"
							class="min-w-20"
							onclick={() => item.rss_url && onUnsubscribe(item.rss_url)}
							title={t.podcasts.unsubscribe}
						>
							{t.podcasts.unsubscribe}
						</Button>
					{:else if item.rss_url}
						<Button
							size="sm"
							variant="outline"
							class="min-w-20"
							onclick={() => item.rss_url && onSubscribe(item.rss_url)}
						>
							<PlusIcon data-icon="inline-start" />
							{t.podcasts.addButton}
						</Button>
					{:else}
						<Badge variant="outline">{t.podcasts.noRssUrl}</Badge>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</div>
