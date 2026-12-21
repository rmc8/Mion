<script lang="ts">
	import { onMount } from 'svelte';
	import * as Table from '$lib/components/ui/table';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { apiRequest, authStore, type StatsOverview } from '$lib/api/client.svelte';
	import { formatHumanDuration } from '$lib/utils/format';

	const t = $derived(messages());
	const weekdays = $derived(
		i18n.locale === 'ja'
			? ['月', '火', '水', '木', '金', '土', '日']
			: ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']
	);

	let stats = $state<StatsOverview | null>(null);
	let loading = $state(true);

	const maxWeekDay = $derived(
		stats ? Math.max(...stats.current_week_days.map((d) => d.seconds), 1) : 1
	);
	const maxWeekday = $derived(stats ? Math.max(...stats.weekday_seconds, 1) : 1);

	async function load() {
		if (!authStore.token) {
			loading = false;
			return;
		}
		try {
			stats = await apiRequest<StatsOverview>('/api/v1/stats/overview');
		} finally {
			loading = false;
		}
	}

	onMount(load);
</script>

<div class="flex flex-col gap-10">
	<div class="flex flex-col gap-1 border-b border-border pb-4">
		<h1 class="text-2xl font-semibold tracking-tight">{t.stats.title}</h1>
		<p class="text-sm text-muted-foreground">{t.stats.subtitle}</p>
	</div>

	{#if loading}
		<div class="grid grid-cols-2 gap-6 lg:grid-cols-4">
			{#each [0, 1, 2, 3] as idx (idx)}
				<Skeleton class="h-16 rounded-md" />
			{/each}
		</div>
	{:else if !stats || stats.session_count === 0}
		<p class="text-sm text-muted-foreground">{t.stats.empty}</p>
	{:else}
		<div class="grid grid-cols-2 gap-6 lg:grid-cols-4">
			<div class="flex flex-col gap-1">
				<span class="text-xs text-muted-foreground">{t.stats.totalTime}</span>
				<span class="font-mono text-3xl font-medium tracking-tight tabular-nums">
					{formatHumanDuration(stats.total_seconds)}
				</span>
			</div>
			<div class="flex flex-col gap-1">
				<span class="text-xs text-muted-foreground">{t.stats.sessions}</span>
				<span class="font-mono text-3xl font-medium tracking-tight tabular-nums">
					{stats.session_count}
				</span>
			</div>
			<div class="flex flex-col gap-1">
				<span class="text-xs text-muted-foreground">{t.stats.completedEpisodes}</span>
				<span class="font-mono text-3xl font-medium tracking-tight tabular-nums">
					{stats.year_review.completed_episodes}
				</span>
			</div>
			<div class="flex flex-col gap-1">
				<span class="text-xs text-muted-foreground">{t.stats.timeSaved}</span>
				<span class="font-mono text-3xl font-medium tracking-tight tabular-nums">
					{formatHumanDuration(stats.speed_saved_seconds + stats.skip_saved_seconds)}
				</span>
			</div>
		</div>

		<div class="grid grid-cols-1 gap-x-10 gap-y-8 border-t border-border pt-8 lg:grid-cols-12">
			<section class="flex flex-col gap-4 lg:col-span-5">
				<div class="flex items-baseline justify-between">
					<h2 class="text-sm font-medium">{t.stats.last7Days}</h2>
					<span class="font-mono text-xs text-muted-foreground tabular-nums">
						{formatHumanDuration(stats.current_week_seconds)} · {stats.current_week_sessions}
					</span>
				</div>
				<div class="grid h-36 grid-cols-7 gap-2">
					{#each stats.current_week_days as day (day.date)}
						<div class="flex flex-col justify-end text-center">
							<div class="flex flex-1 items-end rounded-t bg-secondary">
								<div
									class="w-full rounded-t {day.is_today ? 'bg-primary' : 'bg-primary/45'}"
									style:height={`${day.seconds > 0 ? Math.max((day.seconds / maxWeekDay) * 100, 6) : 0}%`}
									title={`${day.date}: ${formatHumanDuration(day.seconds)}`}
								></div>
							</div>
							<span class="mt-2 font-mono text-xs text-muted-foreground tabular-nums">
								{day.date.slice(8)}
							</span>
						</div>
					{/each}
				</div>
			</section>

			<section class="flex flex-col gap-4 lg:col-span-7">
				<div class="flex items-baseline justify-between">
					<h2 class="text-sm font-medium">{t.stats.yearSummary} ({stats.year_review.year})</h2>
					<span class="truncate text-xs text-muted-foreground">
						{stats.year_review.top_podcast ?? t.common.unknown}
					</span>
				</div>
				<div class="grid grid-cols-2 gap-6 border-t border-border pt-4 sm:grid-cols-4">
					<div>
						<p class="text-xs text-muted-foreground">{t.stats.activeDays}</p>
						<p class="mt-1 font-mono text-2xl font-medium tabular-nums">
							{stats.year_review.active_days}
						</p>
					</div>
					<div>
						<p class="text-xs text-muted-foreground">{t.stats.longestStreak}</p>
						<p class="mt-1 font-mono text-2xl font-medium tabular-nums">
							{stats.year_review.longest_streak}
						</p>
					</div>
					<div>
						<p class="text-xs text-muted-foreground">{t.stats.bestMonth}</p>
						<p class="mt-1 font-mono text-2xl font-medium tabular-nums">
							{stats.year_review.best_month ?? '-'}
						</p>
					</div>
					<div>
						<p class="text-xs text-muted-foreground">{t.stats.avgSession}</p>
						<p class="mt-1 font-mono text-2xl font-medium tabular-nums">
							{formatHumanDuration(stats.avg_session_seconds)}
						</p>
					</div>
				</div>
			</section>
		</div>

		<div class="grid grid-cols-1 gap-x-10 gap-y-8 border-t border-border pt-8 lg:grid-cols-12">
			<section class="flex flex-col gap-3 lg:col-span-7">
				<h2 class="text-sm font-medium">{t.stats.topPodcasts}</h2>
				<ul class="divide-y divide-border border-y border-border">
					{#each stats.top_podcasts as show, index (show.podcast_id)}
						<li class="flex items-center justify-between gap-3 py-2.5">
							<div class="flex min-w-0 items-center gap-3">
								<span class="w-5 font-mono text-xs text-muted-foreground tabular-nums">{index + 1}</span>
								<span class="truncate text-sm">{show.title}</span>
							</div>
							<span class="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
								{formatHumanDuration(show.seconds)} · {show.share_pct}%
							</span>
						</li>
					{/each}
				</ul>
			</section>

			<section class="flex flex-col gap-3 lg:col-span-5">
				<h2 class="text-sm font-medium">{t.stats.weekdays}</h2>
				<div class="flex flex-col gap-3 border-t border-border pt-4">
					{#each stats.weekday_seconds as secs, idx (idx)}
						<div class="flex items-center gap-3">
							<span class="w-8 text-xs text-muted-foreground">{weekdays[idx]}</span>
							<div class="h-1.5 flex-1 overflow-hidden rounded-full bg-secondary">
								<div
									class="h-full rounded-full bg-primary"
									style:width={`${(secs / maxWeekday) * 100}%`}
								></div>
							</div>
							<span class="w-12 text-right font-mono text-xs text-muted-foreground tabular-nums">
								{formatHumanDuration(secs)}
							</span>
						</div>
					{/each}
				</div>
			</section>
		</div>

		<section class="flex flex-col gap-3 border-t border-border pt-8">
			<h2 class="text-sm font-medium">{t.stats.recentSessions}</h2>
			<div class="overflow-x-auto border-y border-border">
				<Table.Root>
					<Table.Header>
						<Table.Row>
							<Table.Head>{t.stats.tableShow}</Table.Head>
							<Table.Head>{t.stats.tableEpisode}</Table.Head>
							<Table.Head>{t.stats.tableClient}</Table.Head>
							<Table.Head class="text-right">{t.stats.tableDuration}</Table.Head>
						</Table.Row>
					</Table.Header>
					<Table.Body>
						{#each stats.recent_sessions as session (session.id)}
							<Table.Row>
								<Table.Cell class="max-w-44 truncate">{session.podcast_title}</Table.Cell>
								<Table.Cell class="max-w-60 truncate text-muted-foreground">
									{session.episode_title}
								</Table.Cell>
								<Table.Cell class="font-mono text-xs text-muted-foreground">
									{session.client}
								</Table.Cell>
								<Table.Cell class="text-right font-mono text-xs tabular-nums">
									{formatHumanDuration(session.delta_seconds)}
								</Table.Cell>
							</Table.Row>
						{/each}
					</Table.Body>
				</Table.Root>
			</div>
		</section>
	{/if}
</div>
