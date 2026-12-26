<script lang="ts">
	import { CalendarRange, ChevronLeft, ChevronRight, Clock, Flame, Headphones, Trophy } from '@lucide/svelte';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { apiRequest, type StatsOverview } from '$lib/api/client.svelte';
	import { formatHumanDuration } from '$lib/utils/format';
	import { cn } from '$lib/utils';
	import { withBase } from '$lib/api/base';
	import { untrack } from 'svelte';

	let {
		open = $bindable(),
		stats,
		selectedScope
	}: {
		open: boolean;
		stats: StatsOverview | null;
		selectedScope: string;
	} = $props();

	const REVIEW_SLIDE_COUNT = 4;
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
	const weekdays = $derived.by(() => {
		const fmt = new Intl.DateTimeFormat(intlLocale, { weekday: 'short' });
		// 2024-01-01 is a Monday; day index 0 maps to Monday.
		return Array.from({ length: 7 }, (_, i) => fmt.format(new Date(2024, 0, 1 + i)));
	});
	const monthLabels = $derived.by(() => {
		const fmt = new Intl.DateTimeFormat(intlLocale, { month: 'short' });
		return Array.from({ length: 12 }, (_, i) => fmt.format(new Date(2024, i, 1)));
	});

	let reviewSlide = $state(0);
	let reviewStats = $state<StatsOverview | null>(null);
	let reviewLoading = $state(false);

	async function loadReview(scope: string) {
		if (!stats) return;
		const targetYear = scope === 'all' ? String(stats.year_review.year) : scope;
		reviewSlide = 0;

		if (stats.scope === 'year' && String(stats.year_review.year) === targetYear) {
			reviewStats = stats;
			return;
		}
		reviewLoading = true;
		try {
			reviewStats = await apiRequest<StatsOverview>(
				`/api/v1/stats/overview?year=${encodeURIComponent(targetYear)}`
			);
		} finally {
			reviewLoading = false;
		}
	}

	$effect(() => {
		if (open) {
			const scope = selectedScope;
			untrack(() => void loadReview(scope));
		}
	});

	function handleReviewKeydown(event: KeyboardEvent) {
		if (!open) return;
		if (event.key === 'ArrowRight' && reviewSlide < REVIEW_SLIDE_COUNT - 1) {
			reviewSlide += 1;
		} else if (event.key === 'ArrowLeft' && reviewSlide > 0) {
			reviewSlide -= 1;
		}
	}
</script>

<svelte:window onkeydown={handleReviewKeydown} />

<!-- Audiobookshelf-style Year in Review Dialog -->
<Dialog.Root bind:open>
	<Dialog.Content class="overflow-hidden sm:max-w-lg">
		<Dialog.Header class="min-w-0">
			<Dialog.Title class="flex items-center gap-2">
				<CalendarRange class="size-4 text-primary" />
				{reviewStats ? `${reviewStats.year_review.year} — ${t.stats.reviewTitle}` : t.stats.reviewTitle}
			</Dialog.Title>
			<Dialog.Description>
				{#if reviewSlide === 0}
					{t.stats.reviewOverview}
				{:else if reviewSlide === 1}
					{t.stats.reviewShows}
				{:else if reviewSlide === 2}
					{t.stats.reviewHabits}
				{:else}
					{t.stats.reviewHighlights}
				{/if}
			</Dialog.Description>
		</Dialog.Header>

		{#if reviewLoading}
			<div class="flex flex-col gap-4 py-6">
				<Skeleton class="h-12 w-2/3" />
				<Skeleton class="h-24 w-full" />
			</div>
		{:else if !reviewStats || reviewStats.year_review.seconds === 0}
			<p class="py-10 text-center text-sm text-muted-foreground">{t.stats.reviewNoData}</p>
		{:else}
			<div class="min-h-64 min-w-0 py-2">
				{#if reviewSlide === 0}
					<div class="flex flex-col items-center gap-6 py-4 text-center">
						<div class="flex flex-col gap-1">
							<span class="font-mono text-xs text-muted-foreground tabular-nums">
								{reviewStats.year_review.year}
							</span>
							<p class="font-mono text-5xl font-semibold tracking-tight tabular-nums">
								{formatHumanDuration(reviewStats.year_review.seconds)}
							</p>
							<p class="text-sm text-muted-foreground">{t.stats.totalTime}</p>
						</div>

						<div class="grid w-full grid-cols-3 gap-4 border-t border-border pt-5">
							<div class="flex flex-col gap-1">
								<span class="font-mono text-2xl font-medium tabular-nums">
									{reviewStats.year_review.active_days}
								</span>
								<span class="text-xs text-muted-foreground">{t.stats.activeDays}</span>
							</div>
							<div class="flex flex-col gap-1">
								<span class="font-mono text-2xl font-medium tabular-nums">
									{reviewStats.year_review.completed_episodes}
								</span>
								<span class="text-xs text-muted-foreground">{t.stats.completedEpisodes}</span>
							</div>
							<div class="flex flex-col gap-1">
								<span class="font-mono text-2xl font-medium tabular-nums">
									{reviewStats.year_review.unique_podcasts ?? reviewStats.top_podcasts.length}
								</span>
								<span class="text-xs text-muted-foreground">{t.stats.reviewUniqueShows}</span>
							</div>
						</div>
					</div>
				{:else if reviewSlide === 1}
					<div class="flex min-w-0 flex-col gap-5">
						{#if reviewStats.top_podcasts[0]}
							<div class="flex min-w-0 items-center gap-4 border-b border-border pb-4">
								{#if reviewStats.top_podcasts[0].image_url}
									<img
										src={reviewStats.top_podcasts[0].image_url}
										alt=""
										loading="lazy"
										decoding="async"
										class="size-20 shrink-0 rounded-lg object-cover"
									/>
								{:else}
									<div class="flex size-20 shrink-0 items-center justify-center rounded-lg bg-secondary">
										<Headphones class="size-7 text-muted-foreground" />
									</div>
								{/if}
								<div class="flex min-w-0 flex-1 flex-col gap-1">
									<span class="flex items-center gap-1 text-xs font-medium text-primary">
										<Trophy class="size-3.5 shrink-0" />
										#1 {t.stats.topPodcast}
									</span>
									<p class="line-clamp-2 break-words text-base font-semibold leading-snug">
										{reviewStats.top_podcasts[0].title}
									</p>
									<p class="font-mono text-xs text-muted-foreground tabular-nums">
										{formatHumanDuration(reviewStats.top_podcasts[0].seconds)} · {reviewStats.top_podcasts[0].share_pct}%
									</p>
								</div>
							</div>
						{/if}

						<ul class="flex min-w-0 flex-col gap-2.5">
							{#each reviewStats.top_podcasts.slice(1, 5) as show, idx (show.podcast_id)}
								<li class="flex min-w-0 items-center justify-between gap-3">
									<div class="flex min-w-0 flex-1 items-center gap-2.5">
										<span class="w-4 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
											{idx + 2}
										</span>
										<span class="truncate text-sm">{show.title}</span>
									</div>
									<span class="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
										{formatHumanDuration(show.seconds)}
									</span>
								</li>
							{/each}
						</ul>
					</div>
				{:else if reviewSlide === 2}
					<div class="grid grid-cols-2 gap-6 py-4">
						<div class="flex flex-col gap-1">
							<span class="text-xs text-muted-foreground">{t.stats.bestMonth}</span>
							<p class="font-mono text-3xl font-semibold tabular-nums">
								{reviewStats.year_review.best_month
									? monthLabels[reviewStats.year_review.best_month - 1]
									: '-'}
							</p>
						</div>
						<div class="flex flex-col gap-1">
							<span class="flex items-center gap-1 text-xs text-muted-foreground">
								<Flame class="size-3.5" />
								{t.stats.longestStreak}
							</span>
							<p class="font-mono text-3xl font-semibold tabular-nums">
								{reviewStats.year_review.longest_streak} {t.stats.days}
							</p>
						</div>
						<div class="flex flex-col gap-1 border-t border-border pt-4">
							<span class="text-xs text-muted-foreground">{t.stats.reviewFavoriteWeekday}</span>
							<p class="font-mono text-2xl font-medium">
								{reviewStats.year_review.best_weekday != null
									? weekdays[reviewStats.year_review.best_weekday]
									: '-'}
							</p>
						</div>
						<div class="flex flex-col gap-1 border-t border-border pt-4">
							<span class="flex items-center gap-1 text-xs text-muted-foreground">
								<Clock class="size-3.5" />
								{t.stats.reviewPeakHour}
							</span>
							<p class="font-mono text-2xl font-medium tabular-nums">
								{reviewStats.year_review.peak_hour != null
									? `${reviewStats.year_review.peak_hour}:00`
									: '-'}
							</p>
						</div>
					</div>
				{:else}
					<div class="flex flex-col gap-5 py-2">
						<div class="grid grid-cols-2 gap-6">
							<div class="flex flex-col gap-1">
								<span class="text-xs text-muted-foreground">{t.stats.timeSaved}</span>
								<p class="font-mono text-3xl font-semibold tabular-nums">
									{formatHumanDuration(
										(reviewStats.year_review.speed_saved_seconds ?? reviewStats.speed_saved_seconds) +
											(reviewStats.year_review.skip_saved_seconds ?? reviewStats.skip_saved_seconds)
									)}
								</p>
							</div>
							<div class="flex flex-col gap-1">
								<span class="text-xs text-muted-foreground">{t.stats.avgSession}</span>
								<p class="font-mono text-3xl font-semibold tabular-nums">
									{formatHumanDuration(reviewStats.avg_session_seconds)}
								</p>
							</div>
						</div>

						{#if reviewStats.year_review.longest_completed_episode}
							<div class="flex min-w-0 flex-col gap-1 border-t border-border pt-4">
								<span class="text-xs text-muted-foreground">{t.stats.reviewLongestEpisode}</span>
								<a
									href={withBase(`/episodes/${reviewStats.year_review.longest_completed_episode.episode_id}`)}
									class="line-clamp-2 break-words text-sm font-medium hover:underline"
									onclick={() => (open = false)}
								>
									{reviewStats.year_review.longest_completed_episode.title}
								</a>
								<span class="font-mono text-xs text-muted-foreground tabular-nums">
									{formatHumanDuration(reviewStats.year_review.longest_completed_episode.duration_seconds)}
								</span>
							</div>
						{/if}
					</div>
				{/if}
			</div>
		{/if}

		<Dialog.Footer class="min-w-0 flex-row items-center justify-between gap-2 sm:justify-between">
			<div class="flex items-center gap-1.5" role="tablist" aria-label={t.stats.slides}>
				{#each [0, 1, 2, 3] as idx (idx)}
					<button
						type="button"
						class={cn(
							'h-1.5 rounded-full transition-[width,background-color] duration-200',
							reviewSlide === idx ? 'w-5 bg-primary' : 'w-1.5 bg-muted-foreground/30'
						)}
						aria-label={`${t.stats.slide} ${idx + 1}`}
						onclick={() => (reviewSlide = idx)}
					></button>
				{/each}
			</div>

			<div class="flex items-center gap-2">
				<Button
					variant="outline"
					size="sm"
					disabled={reviewSlide === 0}
					onclick={() => (reviewSlide = Math.max(0, reviewSlide - 1))}
				>
					<ChevronLeft class="cn-rtl-flip" data-icon="inline-start" />
					{t.stats.reviewPrev}
				</Button>
				{#if reviewSlide < REVIEW_SLIDE_COUNT - 1}
					<Button
						size="sm"
						onclick={() => (reviewSlide = Math.min(REVIEW_SLIDE_COUNT - 1, reviewSlide + 1))}
					>
						{t.stats.reviewNext}
						<ChevronRight class="cn-rtl-flip" data-icon="inline-end" />
					</Button>
				{:else}
					<Button size="sm" onclick={() => (open = false)}>
						{t.stats.reviewClose}
					</Button>
				{/if}
			</div>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
