<script lang="ts">
	import { onMount } from 'svelte';
	import * as Card from '$lib/components/ui/card';
	import * as Table from '$lib/components/ui/table';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { apiRequest, authStore, type StatsOverview } from '$lib/api/client';
	import { formatHumanDuration } from '$lib/utils/format';

	const t = $derived(messages());
	const weekdays = $derived(
		i18n.locale === 'ja' ? ['月', '火', '水', '木', '金', '土', '日'] : ['Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat', 'Sun']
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

<div class="flex flex-col gap-8">
	<div class="flex flex-col gap-1">
		<h1 class="text-2xl font-semibold tracking-tight">{t.stats.title}</h1>
		<p class="text-sm text-muted-foreground">{t.stats.subtitle}</p>
	</div>

	{#if loading}
		<div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
			{#each [0, 1, 2, 3] as idx (idx)}
				<Skeleton class="h-28 rounded-lg" />
			{/each}
		</div>
	{:else if !stats || stats.session_count === 0}
		<p class="text-sm text-muted-foreground">{t.stats.empty}</p>
	{:else}
		<div class="grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4">
			<Card.Root>
				<Card.Header>
					<Card.Description>{t.stats.totalTime}</Card.Description>
					<Card.Title class="font-mono text-2xl tabular-nums">
						{formatHumanDuration(stats.total_seconds)}
					</Card.Title>
				</Card.Header>
			</Card.Root>
			<Card.Root>
				<Card.Header>
					<Card.Description>{t.stats.sessions}</Card.Description>
					<Card.Title class="font-mono text-2xl tabular-nums">{stats.session_count}</Card.Title>
				</Card.Header>
			</Card.Root>
			<Card.Root>
				<Card.Header>
					<Card.Description>{t.stats.completedEpisodes}</Card.Description>
					<Card.Title class="font-mono text-2xl tabular-nums">
						{stats.year_review.completed_episodes}
					</Card.Title>
				</Card.Header>
			</Card.Root>
			<Card.Root>
				<Card.Header>
					<Card.Description>{t.stats.timeSaved}</Card.Description>
					<Card.Title class="font-mono text-2xl tabular-nums">
						{formatHumanDuration(stats.speed_saved_seconds + stats.skip_saved_seconds)}
					</Card.Title>
				</Card.Header>
			</Card.Root>
		</div>

		<div class="grid grid-cols-1 gap-6 lg:grid-cols-12">
			<Card.Root class="lg:col-span-5">
				<Card.Header>
					<Card.Title class="text-base">{t.stats.last7Days}</Card.Title>
					<Card.Description class="font-mono tabular-nums">
						{formatHumanDuration(stats.current_week_seconds)} · {stats.current_week_sessions}
					</Card.Description>
				</Card.Header>
				<Card.Content>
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
				</Card.Content>
			</Card.Root>

			<Card.Root class="lg:col-span-7">
				<Card.Header>
					<Card.Title class="text-base">{t.stats.yearSummary} ({stats.year_review.year})</Card.Title>
					<Card.Description>{stats.year_review.top_podcast ?? t.common.unknown}</Card.Description>
				</Card.Header>
				<Card.Content class="grid grid-cols-2 gap-4 sm:grid-cols-4">
					<div>
						<p class="text-xs text-muted-foreground">{t.stats.activeDays}</p>
						<p class="mt-1 font-mono text-xl tabular-nums">
							{stats.year_review.active_days}
						</p>
					</div>
					<div>
						<p class="text-xs text-muted-foreground">{t.stats.longestStreak}</p>
						<p class="mt-1 font-mono text-xl tabular-nums">
							{stats.year_review.longest_streak}
						</p>
					</div>
					<div>
						<p class="text-xs text-muted-foreground">{t.stats.bestMonth}</p>
						<p class="mt-1 font-mono text-xl tabular-nums">
							{stats.year_review.best_month ?? '-'}
						</p>
					</div>
					<div>
						<p class="text-xs text-muted-foreground">{t.stats.avgSession}</p>
						<p class="mt-1 font-mono text-xl tabular-nums">
							{formatHumanDuration(stats.avg_session_seconds)}
						</p>
					</div>
				</Card.Content>
			</Card.Root>

			<Card.Root class="lg:col-span-7">
				<Card.Header>
					<Card.Title class="text-base">{t.stats.topPodcasts}</Card.Title>
				</Card.Header>
				<Card.Content class="flex flex-col gap-3">
					{#each stats.top_podcasts as show, index (show.podcast_id)}
						<div class="flex items-center justify-between gap-3">
							<div class="flex min-w-0 items-center gap-2">
								<span class="w-5 font-mono text-xs text-muted-foreground tabular-nums">{index + 1}</span>
								<span class="truncate text-sm">{show.title}</span>
							</div>
							<span class="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
								{formatHumanDuration(show.seconds)} · {show.share_pct}%
							</span>
						</div>
					{/each}
				</Card.Content>
			</Card.Root>

			<Card.Root class="lg:col-span-5">
				<Card.Header>
					<Card.Title class="text-base">{t.stats.weekdays}</Card.Title>
				</Card.Header>
				<Card.Content class="flex flex-col gap-2.5">
					{#each stats.weekday_seconds as secs, idx (idx)}
						<div class="flex items-center gap-3">
							<span class="w-8 text-xs text-muted-foreground">{weekdays[idx]}</span>
							<div class="h-2 flex-1 overflow-hidden rounded-full bg-secondary">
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
				</Card.Content>
			</Card.Root>
		</div>

		<Card.Root>
			<Card.Header>
				<Card.Title class="text-base">{t.stats.recentSessions}</Card.Title>
			</Card.Header>
			<Card.Content>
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
								<Table.Cell class="max-w-60 truncate text-muted-foreground">{session.episode_title}</Table.Cell>
								<Table.Cell class="font-mono text-xs text-muted-foreground">{session.client}</Table.Cell>
								<Table.Cell class="text-right font-mono text-xs tabular-nums">
									{formatHumanDuration(session.delta_seconds)}
								</Table.Cell>
							</Table.Row>
						{/each}
					</Table.Body>
				</Table.Root>
			</Card.Content>
		</Card.Root>
	{/if}
</div>
