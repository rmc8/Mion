<script lang="ts">
	import { onMount } from 'svelte';
	import * as Select from '$lib/components/ui/select';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import * as Empty from '$lib/components/ui/empty';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, type PodcastSearchResult } from '$lib/api/client.svelte';
	import { PODCAST_CATEGORIES } from '$lib/podcast-categories';
	import DiscoverResultRow from './DiscoverResultRow.svelte';

	interface PreviewSeed {
		title: string;
		author: string | null;
		image_url: string | null;
		rss_url: string;
	}

	let {
		subscribedUrls,
		onSubscribe,
		onUnsubscribe,
		onPreview
	}: {
		subscribedUrls: Set<string>;
		onSubscribe: (url: string) => void;
		onUnsubscribe: (url: string) => void;
		onPreview: (item: PreviewSeed) => void;
	} = $props();

	const t = $derived(messages());
	const LANGUAGES = [
		{ code: '', label: '' },
		{ code: 'ja', label: '日本語' },
		{ code: 'en', label: 'English' },
		{ code: 'de', label: 'Deutsch' },
		{ code: 'fr', label: 'Français' },
		{ code: 'es', label: 'Español' },
		{ code: 'ko', label: '한국어' },
		{ code: 'zh', label: '中文' },
		{ code: 'pt', label: 'Português' },
		{ code: 'it', label: 'Italiano' },
		{ code: 'ru', label: 'Русский' },
		{ code: 'nl', label: 'Nederlands' },
		{ code: 'pl', label: 'Polski' },
		{ code: 'tr', label: 'Türkçe' },
		{ code: 'hi', label: 'हिन्दी' },
		{ code: 'id', label: 'Bahasa Indonesia' },
		{ code: 'th', label: 'ไทย' },
		{ code: 'vi', label: 'Tiếng Việt' },
		{ code: 'uk', label: 'Українська' },
		{ code: 'ar', label: 'العربية' }
	];

	let items = $state.raw<PodcastSearchResult[]>([]);
	let loading = $state(false);
	let error = $state<string | null>(null);
	let lang = $state('ja');
	let category = $state('all');

	const languageLabel = $derived.by(() => {
		const selected = LANGUAGES.find((item) => item.code === lang);
		if (!selected || selected.code === '') return t.podcasts.allLanguages;
		return selected.label;
	});
	const categoryOptions = $derived([
		{ value: 'all', label: t.podcasts.allCategories },
		...PODCAST_CATEGORIES.map((item) => ({
			value: item.id,
			label: i18n.locale === 'ja' ? item.ja : item.en
		}))
	]);
	const categoryLabel = $derived(categoryOptions.find((item) => item.value === category)?.label ?? '');

	async function load() {
		loading = true;
		error = null;
		try {
			const params = new URLSearchParams({ limit: '20' });
			if (lang) params.set('lang', lang);
			if (category !== 'all') params.set('cat', category);
			items = await apiRequest<PodcastSearchResult[]>(
				`/api/v1/podcasts/podcastindex/trending?${params.toString()}`
			);
		} catch (err) {
			error = err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			items = [];
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void load();
	});
</script>

<div class="flex flex-col gap-4">
	<div class="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
		<p class="text-sm text-muted-foreground">{t.podcasts.trendingSubtitle}</p>
		<div class="flex flex-wrap items-center gap-2">
			<div class="w-full sm:w-44">
				<Select.Root
					type="single"
					value={lang}
					onValueChange={(value) => {
						lang = value;
						void load();
					}}
				>
					<Select.Trigger class="w-full" aria-label={t.podcasts.language}>
						{languageLabel}
					</Select.Trigger>
					<Select.Content>
						<Select.Group>
							{#each LANGUAGES as item (item.code)}
								<Select.Item value={item.code} label={item.code === '' ? t.podcasts.allLanguages : item.label} />
							{/each}
						</Select.Group>
					</Select.Content>
				</Select.Root>
			</div>
			<div class="w-full sm:w-48">
				<Select.Root
					type="single"
					value={category}
					onValueChange={(value) => {
						category = value;
						void load();
					}}
				>
					<Select.Trigger class="w-full" aria-label={t.podcasts.genreLabel}>
						{categoryLabel}
					</Select.Trigger>
					<Select.Content>
						<Select.Group>
							{#each categoryOptions as option (option.value)}
								<Select.Item value={option.value} label={option.label} />
							{/each}
						</Select.Group>
					</Select.Content>
				</Select.Root>
			</div>
		</div>
	</div>

	{#if error}
		<p class="text-sm text-destructive">{error}</p>
	{/if}

	{#if loading}
		<div class="flex flex-col divide-y divide-border border-y border-border">
			{#each [0, 1, 2, 3, 4] as row (row)}
				<div class="flex items-center gap-3 py-3">
					<Skeleton class="size-12 shrink-0 rounded-md" />
					<div class="flex flex-1 flex-col gap-2">
						<Skeleton class="h-4 w-48" />
						<Skeleton class="h-3 w-32" />
					</div>
				</div>
			{/each}
		</div>
	{:else if items.length === 0 && !error}
		<Empty.Root class="border-0 p-4">
			<Empty.Header>
				<Empty.Title>{t.podcasts.trendingEmpty}</Empty.Title>
			</Empty.Header>
		</Empty.Root>
	{:else if items.length > 0}
		<ul class="divide-y divide-border border-y border-border">
			{#each items as item (item.rss_url)}
				<DiscoverResultRow
					{item}
					subscribed={subscribedUrls.has(item.rss_url)}
					onPreview={onPreview}
					onSubscribe={onSubscribe}
					onUnsubscribe={onUnsubscribe}
				/>
			{/each}
		</ul>
	{/if}
</div>
