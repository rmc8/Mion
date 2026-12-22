<script lang="ts">
	import { onMount } from 'svelte';
	import {
		CalendarRange,
		ChevronLeft,
		ChevronRight,
		Clock,
		Flame,
		Headphones,
		Trophy
	} from '@lucide/svelte';
	import * as Table from '$lib/components/ui/table';
	import * as Select from '$lib/components/ui/select';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { apiRequest, authStore, type StatsOverview } from '$lib/api/client.svelte';
	import { formatHumanDuration } from '$lib/utils/format';
	import { withBase } from '$lib/api/base';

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

	let stats = $state.raw<StatsOverview | null>(null);
	let selectedScope = $state<string>('all');
	let loading = $state(true);

	// Year-in-Review dialog state
	let reviewOpen = $state(false);
	let reviewSlide = $state(0);
	let reviewStats = $state<StatsOverview | null>(null);
	let reviewLoading = $state(false);
	const REVIEW_SLIDE_COUNT = 4;

	const maxWeekDay = $derived(
		stats ? Math.max(...stats.current_week_days.map((d) => d.seconds), 1) : 1
	);
	const maxWeekday = $derived(stats ? Math.max(...stats.weekday_seconds, 1) : 1);
	const maxTopPodcast = $derived(
		stats && stats.top_podcasts.length > 0
			? Math.max(...stats.top_podcasts.map((s) => s.seconds), 1)
			: 1
	);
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
	const availableYears = $derived.by(() => {
		const yrs = stats?.year_review.available_years ?? [];
		if (yrs.length > 0) return yrs;
		return stats ? [stats.year_review.year] : [];
	});
	const scopeLabel = $derived(selectedScope === 'all' ? t.stats.allTime : selectedScope);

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
		// Use the 90th percentile of active days as the scale cap so outliers hit level 4
		// without flattening the gradient across normal days.
		const activeSeconds = stats.daily_activity
			.map((d) => d.seconds)
			.filter((s) => s > 0)
			.sort((a, b) => a - b);
		const p90Index = Math.max(0, Math.floor((activeSeconds.length - 1) * 0.9));
		const scaleMax = Math.max(activeSeconds[p90Index] ?? 0, 1);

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
					const ratio = secs / scaleMax;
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

	let hoveredCell = $state<HeatmapCell | null>(null);

	function levelClass(level: HeatmapCell['level'], inYear: boolean): string {
		if (!inYear) return 'bg-transparent';
		switch (level) {
			case 1:
				return 'bg-primary/20';
			case 2:
				return 'bg-primary/40';
			case 3:
				return 'bg-primary/60';
			case 4:
				return 'bg-primary/80';
			default:
				return 'bg-secondary';
		}
	}

	async function load(scope: string = 'all') {
		if (!authStore.token) {
			loading = false;
			return;
		}
		loading = true;
		try {
			const qs = scope === 'all' ? '?year=all' : `?year=${encodeURIComponent(scope)}`;
			const res = await apiRequest<StatsOverview>(`/api/v1/stats/overview${qs}`);
			stats = res;
			selectedScope = res.scope === 'year' ? String(res.year_review.year) : 'all';
		} finally {
			loading = false;
		}
	}

	async function openYearReview() {
		if (!stats) return;
		const targetYear =
			selectedScope === 'all' ? String(stats.year_review.year) : selectedScope;
		reviewSlide = 0;
		reviewOpen = true;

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

	function handleReviewKeydown(event: KeyboardEvent) {
		if (!reviewOpen) return;
		if (event.key === 'ArrowRight' && reviewSlide < REVIEW_SLIDE_COUNT - 1) {
			reviewSlide += 1;
		} else if (event.key === 'ArrowLeft' && reviewSlide > 0) {
			reviewSlide -= 1;
		}
	}

	function exportStatsJson() {
		if (!stats) return;
		const blob = new Blob([JSON.stringify(stats, null, 2)], { type: 'application/json' });
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = `mion-stats-${selectedScope}.json`;
		a.click();
		URL.revokeObjectURL(url);
	}

	function exportStatsCsv() {
		if (!stats) return;
		const rows = ['date,seconds,sessions'];
		for (const d of stats.daily_activity) {
			rows.push(`${d.date},${d.seconds},${d.sessions}`);
		}
		const blob = new Blob([rows.join('\n') + '\n'], { type: 'text/csv;charset=utf-8' });
		const url = URL.createObjectURL(blob);
		const a = document.createElement('a');
		a.href = url;
		a.download = `mion-stats-${selectedScope}.csv`;
		a.click();
		URL.revokeObjectURL(url);
	}

	function heatmapMonthLabel(week: HeatmapCell[]): string {
		const first = week.find((c) => c.inYear && c.date.endsWith('-01'));
		if (!first) return '';
		const monthIdx = Number(first.date.slice(5, 7)) - 1;
		return monthLabels[monthIdx] ?? '';
	}

	const momDeltaPct = $derived.by(() => {
		const nowMonth = new Date().getMonth();
		const cur = monthlySeconds[nowMonth] ?? 0;
		const prev = nowMonth > 0 ? (monthlySeconds[nowMonth - 1] ?? 0) : 0;
		if (prev <= 0 || cur <= 0) return null;
		return Math.round(((cur - prev) / prev) * 100);
	});

	onMount(() => {
		void load('all');
	});
</script>

<svelte:window onkeydown={handleReviewKeydown} />

<div class="flex flex-col gap-10">
	<div class="flex flex-wrap items-end justify-between gap-4 border-b border-border pb-4">
		<div class="flex flex-col gap-1">
			<h1 class="text-2xl font-semibold tracking-tight">{t.stats.title}</h1>
			<p class="text-sm text-muted-foreground">{t.stats.subtitle}</p>
		</div>

		{#if stats}
			<div class="flex flex-wrap items-center gap-2">
				<Button variant="outline" size="sm" onclick={exportStatsCsv}>CSV</Button>
				<Button variant="outline" size="sm" onclick={exportStatsJson}>JSON</Button>
				<Select.Root
					type="single"
					value={selectedScope}
					onValueChange={(value) => {
						selectedScope = value;
						void load(value);
					}}
				>
					<Select.Trigger class="w-28 font-mono tabular-nums" aria-label="Year">
						{scopeLabel}
					</Select.Trigger>
					<Select.Content>
						<Select.Group>
							<Select.Item value="all" label={t.stats.allTime} />
							{#each availableYears as yr (yr)}
								<Select.Item value={String(yr)} label={String(yr)} />
							{/each}
						</Select.Group>
					</Select.Content>
				</Select.Root>

				<Button variant="outline" size="default" onclick={openYearReview}>
					<CalendarRange data-icon="inline-start" />
					{t.stats.openYearReview}
				</Button>
			</div>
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
					{stats.session_count.toLocaleString()}
				</span>
			</div>
			<div class="flex flex-col gap-1">
				<span class="text-xs text-muted-foreground">{t.stats.completedEpisodes}</span>
				<span class="font-mono text-3xl font-medium tracking-tight tabular-nums">
					{stats.year_review.completed_episodes.toLocaleString()}
				</span>
			</div>
			<div class="flex flex-col gap-1">
				{#if stats.speed_saved_seconds + stats.skip_saved_seconds > 0}
					<span class="text-xs text-muted-foreground">{t.stats.timeSaved}</span>
					<span class="font-mono text-3xl font-medium tracking-tight tabular-nums">
						{formatHumanDuration(stats.speed_saved_seconds + stats.skip_saved_seconds)}
					</span>
				{:else}
					<span class="text-xs text-muted-foreground">{t.stats.last7Days}</span>
					<span class="font-mono text-3xl font-medium tracking-tight tabular-nums">
						{formatHumanDuration(stats.current_week_seconds)}
					</span>
				{/if}
			</div>
		</div>

		<!-- Calendar Heatmap -->
		<section class="flex flex-col gap-3 border-t border-border pt-8">
			<div class="flex flex-wrap items-baseline justify-between gap-2">
				<div class="flex flex-wrap items-baseline gap-3">
					<h2 class="text-sm font-medium">{t.stats.activity} ({stats.year_review.year})</h2>
					{#if hoveredCell}
						<span class="text-xs text-muted-foreground tabular-nums">
							{hoveredCell.date} · {formatHumanDuration(hoveredCell.seconds)} ({hoveredCell.sessions})
						</span>
					{/if}
				</div>
				<div class="flex items-center gap-1.5 text-xs text-muted-foreground">
					<span>{t.stats.heatmapLess}</span>
					<span class="size-2.5 rounded-[2px] bg-secondary"></span>
					<span class="size-2.5 rounded-[2px] bg-primary/20"></span>
					<span class="size-2.5 rounded-[2px] bg-primary/40"></span>
					<span class="size-2.5 rounded-[2px] bg-primary/60"></span>
					<span class="size-2.5 rounded-[2px] bg-primary/80"></span>
					<span>{t.stats.heatmapMore}</span>
				</div>
			</div>

			<div class="overflow-x-auto pb-1">
				<div class="inline-flex flex-col gap-1">
					<div class="flex gap-1">
						{#each heatmapWeeks as week, wi (wi)}
							<span class="h-3.5 w-3 overflow-visible whitespace-nowrap text-xs leading-none text-muted-foreground">
								{heatmapMonthLabel(week)}
							</span>
						{/each}
					</div>
					<div class="inline-flex gap-1" role="grid" aria-label={t.stats.activity}>
					{#each heatmapWeeks as week, wi (wi)}
						<div class="flex flex-col gap-1">
							{#each week as cell (cell.date)}
								<button
									type="button"
									disabled={!cell.inYear}
									class="size-3 rounded-[2px] transition-colors hover:ring-1 hover:ring-foreground/30 focus-visible:outline-none focus-visible:ring-1 focus-visible:ring-ring disabled:pointer-events-none {levelClass(cell.level, cell.inYear)}"
									onmouseenter={() => (hoveredCell = cell)}
									onfocus={() => (hoveredCell = cell)}
									onmouseleave={() => (hoveredCell = null)}
									aria-label={cell.inYear
										? `${cell.date}: ${formatHumanDuration(cell.seconds)} (${cell.sessions})`
										: undefined}
								></button>
							{/each}
						</div>
					{/each}
					</div>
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
							{stats.year_review.best_month ? monthLabels[stats.year_review.best_month - 1] : '-'}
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
				<div class="flex items-baseline gap-2">
					<h2 class="text-sm font-medium">{t.stats.monthly} ({stats.year_review.year})</h2>
					{#if momDeltaPct !== null}
						<span class="font-mono text-xs text-muted-foreground tabular-nums">
							{momDeltaPct >= 0 ? `+${momDeltaPct}%` : `${momDeltaPct}%`} MoM
						</span>
					{/if}
				</div>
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
							<span class="mt-1.5 font-mono text-xs text-muted-foreground tabular-nums">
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
							<span class="mt-1.5 h-4 font-mono text-xs leading-4 text-muted-foreground tabular-nums">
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
								<a
									href={withBase(`/podcasts/${show.podcast_id}`)}
									class="flex min-w-0 items-center gap-3 hover:opacity-85"
								>
									<span class="w-4 shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
										{index + 1}
									</span>
									{#if show.image_url}
										<img
											src={show.image_url}
											alt=""
											loading="lazy"
											decoding="async"
											class="size-8 shrink-0 rounded object-cover"
										/>
									{:else}
										<div class="size-8 shrink-0 rounded bg-secondary"></div>
									{/if}
									<span class="truncate text-sm font-medium">{show.title}</span>
								</a>
								<span class="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
									{formatHumanDuration(show.seconds)} · {show.share_pct}%
								</span>
							</div>
							<div class="ms-7 h-1 overflow-hidden rounded-full bg-secondary">
								<div
									class="h-full rounded-full bg-primary/70"
									style:width={`${(show.seconds / maxTopPodcast) * 100}%`}
								></div>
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
								<span class="w-12 text-end font-mono text-xs text-muted-foreground tabular-nums">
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
									<span class="w-12 text-end font-mono text-xs text-muted-foreground tabular-nums">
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
							<Table.Head class="text-end">{t.stats.tableDuration}</Table.Head>
						</Table.Row>
					</Table.Header>
					<Table.Body>
						{#each stats.recent_sessions as session (session.id)}
							<Table.Row>
								<Table.Cell class="max-w-44 truncate">{session.podcast_title}</Table.Cell>
								<Table.Cell class="max-w-60 truncate text-muted-foreground">
									<a href={withBase(`/episodes/${session.episode_id}`)} class="hover:underline">
										{session.episode_title}
									</a>
								</Table.Cell>
								<Table.Cell class="font-mono text-xs text-muted-foreground">
									{session.client}
								</Table.Cell>
								<Table.Cell class="text-end font-mono text-xs tabular-nums">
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

<!-- Audiobookshelf-style Year in Review Dialog -->
<Dialog.Root bind:open={reviewOpen}>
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
									onclick={() => (reviewOpen = false)}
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
			<div class="flex items-center gap-1.5" role="tablist" aria-label="Slides">
				{#each [0, 1, 2, 3] as idx (idx)}
					<button
						type="button"
						class="h-1.5 rounded-full transition-[width,background-color] duration-200 {reviewSlide === idx
							? 'w-5 bg-primary'
							: 'w-1.5 bg-muted-foreground/30'}"
						aria-label={`Slide ${idx + 1}`}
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
					<Button size="sm" onclick={() => (reviewOpen = false)}>
						{t.stats.reviewClose}
					</Button>
				{/if}
			</div>
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
