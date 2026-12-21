<script lang="ts">
	import { onMount } from 'svelte';
	import * as Table from '$lib/components/ui/table';
	import * as Select from '$lib/components/ui/select';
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
	const monthLabels = $derived(
		i18n.locale === 'ja'
			? ['1月', '2月', '3月', '4月', '5月', '6月', '7月', '8月', '9月', '10月', '11月', '12月']
			: ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec']
	);

	let stats = $state<StatsOverview | null>(null);
	let selectedYear = $state<string>('');
	let loading = $state(true);

	const maxWeekDay = $derived(
		stats ? Math.max(...stats.current_week_days.map((d) => d.seconds), 1) : 1
	);
	const maxWeekday = $derived(stats ? Math.max(...stats.weekday_seconds, 1) : 1);
	const monthlySeconds = $derived(stats?.monthly_seconds ?? Array(12).fill(0));
	const maxMonthly = $derived(Math.max(...monthlySeconds, 1));
	const hourlySeconds = $derived(stats?.hourly_seconds ?? Array(24).fill(0));
	const maxHourly = $derived(Math.max(...hourlySeconds, 1));
	const clientEntries = $derived(
		stats ? Object.entries(stats.clients).sort((a, b) => b[1] - a[1]) : []
	);
	const maxClient = $derived(
		clientEntries.length > 0 ? Math.max(...clientEntries.map(([, s]) => s), 1) : 1
	);

	interface HeatmapCell {
		date: string;
		seconds: number;
		sessions: number;
		level: 0 | 1 | 2 | 3 | 4;
		inYear: boolean;
	}

	const heatmapWeeks = $derived.by(() => {
		if (!stats) return [] as HeatmapCell[][];
		const year = stats.year_review.year;
		const map = new Map(stats.daily_activity.map((d) => [d.date, d]));
		const maxDay = Math.max(...stats.daily_activity.map((d) => d.seconds), 1);

		const start = new Date(Date.UTC(year, 0, 1));
		// Align grid start to Monday (Mon=0..Sun=6).
		const startOffset = (start.getUTCDay() + 6) % 7;
		const gridStart = new Date(start);
		gridStart.setUTCDate(start.getUTCDate() - startOffset);

		const end = new Date(Date.UTC(year, 11, 31));
		const weeks: HeatmapCell[][] = [];
		const cursor = new Date(gridStart);

		while (cursor <= end || weeks.length === 0 || (weeks[weeks.length - 1]?.length ?? 0) < 7) {
			const week: HeatmapCell[] = [];
			for (let d = 0; d < 7; d += 1) {
				const iso = cursor.toISOString().slice(0, 10);
				const inYear = cursor.getUTCFullYear() === year;
				const entry = map.get(iso);
				const secs = inYear ? (entry?.seconds ?? 0) : 0;
				const sessions = inYear ? (entry?.sessions ?? 0) : 0;
				let level: 0 | 1 | 2 | 3 | 4 = 0;
				if (secs > 0) {
					const ratio = secs / maxDay;
					if (ratio >= 0.75) level = 4;
					else if (ratio >= 0.5) level = 3;
					else if (ratio >= 0.25) level = 2;
					else level = 1;
				}
				week.push({ date: iso, seconds: secs, sessions, level, inYear });
				cursor.setUTCDate(cursor.getUTCDate() + 1);
			}
			weeks.push(week);
			if (cursor > end) break;
		}
		return weeks;
	});

	function levelClass(level: HeatmapCell['level'], inYear: boolean): string {
		if (!inYear) return 'bg-transparent';
		switch (level) {
			case 1:
				return 'bg-primary/25';
			case 2:
				return 'bg-primary/45';
			case 3:
				return 'bg-primary/70';
			case 4:
				return 'bg-primary';
			default:
				return 'bg-secondary';
		}
	}

	async function load(year?: string) {
		if (!authStore.token) {
			loading = false;
			return;
		}
		loading = true;
		try {
			const qs = year ? `?year=${encodeURIComponent(year)}` : '';
			const res = await apiRequest<StatsOverview>(`/api/v1/stats/overview${qs}`);
			stats = res;
			selectedYear = String(res.year_review.year);
		} finally {
			loading = false;
		}
	}

	onMount(() => {
		void load();
	});
</script>

<div class="flex flex-col gap-10">
	<div class="flex flex-wrap items-end justify-between gap-4 border-b border-border pb-4">
		<div class="flex flex-col gap-1">
			<h1 class="text-2xl font-semibold tracking-tight">{t.stats.title}</h1>
			<p class="text-sm text-muted-foreground">{t.stats.subtitle}</p>
		</div>

		{#if stats && stats.year_review.available_years.length > 1}
			<Select.Root
				type="single"
				value={selectedYear}
				onValueChange={(value) => {
					selectedYear = value;
					void load(value);
				}}
			>
				<Select.Trigger class="w-24 font-mono tabular-nums" aria-label="Year">
					{selectedYear}
				</Select.Trigger>
				<Select.Content>
					<Select.Group>
						{#each stats.year_review.available_years as yr (yr)}
							<Select.Item value={String(yr)} label={String(yr)} />
						{/each}
					</Select.Group>
				</Select.Content>
			</Select.Root>
		{/if}
	</div>

	{#if loading}
		<div class="flex flex-col gap-8">
			<div class="grid grid-cols-2 gap-6 lg:grid-cols-4">
				{#each [0, 1, 2, 3] as idx (idx)}
					<Skeleton class="h-16 rounded-md" />
				{/each}
			</div>
			<Skeleton class="h-32 w-full rounded-md" />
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

		<!-- Calendar Heatmap -->
		<section class="flex flex-col gap-3 border-t border-border pt-8">
			<div class="flex flex-wrap items-baseline justify-between gap-2">
				<h2 class="text-sm font-medium">{t.stats.activity} ({stats.year_review.year})</h2>
				<div class="flex items-center gap-1.5 text-xs text-muted-foreground">
					<span>{t.stats.heatmapLess}</span>
					<span class="size-2.5 rounded-[2px] bg-secondary"></span>
					<span class="size-2.5 rounded-[2px] bg-primary/25"></span>
					<span class="size-2.5 rounded-[2px] bg-primary/45"></span>
					<span class="size-2.5 rounded-[2px] bg-primary/70"></span>
					<span class="size-2.5 rounded-[2px] bg-primary"></span>
					<span>{t.stats.heatmapMore}</span>
				</div>
			</div>

			<div class="overflow-x-auto pb-1">
				<div class="inline-flex gap-1">
					{#each heatmapWeeks as week, wi (wi)}
						<div class="flex flex-col gap-1">
							{#each week as cell (cell.date)}
								<div
									class="size-3 rounded-[2px] {levelClass(cell.level, cell.inYear)}"
									title={cell.inYear
										? `${cell.date}: ${formatHumanDuration(cell.seconds)} (${cell.sessions})`
										: undefined}
								></div>
							{/each}
						</div>
					{/each}
				</div>
			</div>
		</section>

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

		<!-- Monthly & Hourly Charts -->
		<div class="grid grid-cols-1 gap-x-10 gap-y-8 border-t border-border pt-8 lg:grid-cols-12">
			<section class="flex flex-col gap-4 lg:col-span-6">
				<h2 class="text-sm font-medium">{t.stats.monthly} ({stats.year_review.year})</h2>
				<div class="grid h-36 grid-cols-12 gap-1.5">
					{#each monthlySeconds as secs, idx (idx)}
						<div class="flex flex-col justify-end text-center">
							<div class="flex flex-1 items-end rounded-t bg-secondary">
								<div
									class="w-full rounded-t bg-primary/70"
									style:height={`${secs > 0 ? Math.max((secs / maxMonthly) * 100, 6) : 0}%`}
									title={`${monthLabels[idx]}: ${formatHumanDuration(secs)}`}
								></div>
							</div>
							<span class="mt-1.5 font-mono text-[10px] text-muted-foreground tabular-nums">
								{idx + 1}
							</span>
						</div>
					{/each}
				</div>
			</section>

			<section class="flex flex-col gap-4 lg:col-span-6">
				<h2 class="text-sm font-medium">{t.stats.byHour}</h2>
				<div class="grid h-36 grid-cols-24 gap-1">
					{#each hourlySeconds as secs, hour (hour)}
						<div class="flex flex-col justify-end text-center">
							<div class="flex flex-1 items-end rounded-t bg-secondary">
								<div
									class="w-full rounded-t bg-primary/65"
									style:height={`${secs > 0 ? Math.max((secs / maxHourly) * 100, 6) : 0}%`}
									title={`${hour}:00 — ${formatHumanDuration(secs)}`}
								></div>
							</div>
							<span class="mt-1.5 font-mono text-[10px] text-muted-foreground tabular-nums">
								{hour % 6 === 0 ? hour : ''}
							</span>
						</div>
					{/each}
				</div>
			</section>
		</div>

		<div class="grid grid-cols-1 gap-x-10 gap-y-8 border-t border-border pt-8 lg:grid-cols-12">
			<section class="flex flex-col gap-3 lg:col-span-7">
				<h2 class="text-sm font-medium">{t.stats.topPodcasts}</h2>
				<ul class="divide-y divide-border border-y border-border">
					{#each stats.top_podcasts as show, index (show.podcast_id)}
						<li class="flex flex-col gap-1.5 py-3">
							<div class="flex items-center justify-between gap-3">
								<a href="/podcasts/{show.podcast_id}" class="flex min-w-0 items-center gap-3 hover:opacity-85">
									<span class="w-4 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
										{index + 1}
									</span>
									{#if show.image_url}
										<img src={show.image_url} alt="" loading="lazy" class="size-8 shrink-0 rounded object-cover" />
									{:else}
										<div class="size-8 shrink-0 rounded bg-secondary"></div>
									{/if}
									<span class="truncate text-sm font-medium">{show.title}</span>
								</a>
								<span class="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
									{formatHumanDuration(show.seconds)} · {show.share_pct}%
								</span>
							</div>
							<div class="ml-7 h-1 overflow-hidden rounded-full bg-secondary">
								<div class="h-full rounded-full bg-primary/70" style:width={`${show.share_pct}%`}></div>
							</div>
						</li>
					{/each}
				</ul>
			</section>

			<div class="flex flex-col gap-8 lg:col-span-5">
				<section class="flex flex-col gap-3">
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

				{#if clientEntries.length > 0}
					<section class="flex flex-col gap-3">
						<h2 class="text-sm font-medium">{t.stats.clients}</h2>
						<div class="flex flex-col gap-2.5 border-t border-border pt-4">
							{#each clientEntries as [name, secs] (name)}
								<div class="flex items-center gap-3">
									<span class="w-16 truncate font-mono text-xs text-muted-foreground">{name}</span>
									<div class="h-1.5 flex-1 overflow-hidden rounded-full bg-secondary">
										<div
											class="h-full rounded-full bg-primary/65"
											style:width={`${(secs / maxClient) * 100}%`}
										></div>
									</div>
									<span class="w-12 text-right font-mono text-xs text-muted-foreground tabular-nums">
										{formatHumanDuration(secs)}
									</span>
								</div>
							{/each}
						</div>
					</section>
				{/if}
			</div>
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
									<a href="/episodes/{session.episode_id}" class="hover:underline">
										{session.episode_title}
									</a>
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
