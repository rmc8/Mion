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
	import StatsYearReviewDialog from './components/StatsYearReviewDialog.svelte';
	import StatsHeatmap from './components/StatsHeatmap.svelte';
	import { Button } from '$lib/components/ui/button';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import { apiRequest, authStore, type StatsOverview } from '$lib/api/client.svelte';
	import { formatBytes, formatHumanDuration } from '$lib/utils/format';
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

	interface DownloadStats {
		days: number;
		total: number;
		completed: number;
		failed: number;
		total_bytes: number;
		by_podcast: { podcast_id: number; title: string; count: number; bytes: number }[];
		by_client: { client: string; count: number; bytes: number }[];
		recent: {
			id: number;
			episode_id: number;
			episode_title: string | null;
			podcast_title: string | null;
			client: string;
			status: string;
			bytes: number;
			error_message: string | null;
			created_at: string;
		}[];
	}

	let stats = $state.raw<StatsOverview | null>(null);
	let downloadStats = $state.raw<DownloadStats | null>(null);
	let selectedScope = $state<string>('all');
	let loading = $state(true);
	const downloadLabels = $derived(
		i18n.locale === 'ja'
			? {
					title: 'ダウンロード履歴・分析',
					total: '合計',
					completed: '完了',
					failed: '失敗',
					bytes: '転送量',
					topShows: '番組別',
					clients: 'クライアント別',
					recent: '直近のダウンロード',
					status: '状態',
					empty: 'ダウンロード履歴はまだありません'
				}
			: {
					title: 'Download history & analytics',
					total: 'Total',
					completed: 'Completed',
					failed: 'Failed',
					bytes: 'Bytes',
					topShows: 'By show',
					clients: 'By client',
					recent: 'Recent downloads',
					status: 'Status',
					empty: 'No download history yet'
				}
	);

	let reviewOpen = $state(false);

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

	const momDeltaPct = $derived.by(() => {
		const nowMonth = new Date().getMonth();
		const cur = monthlySeconds[nowMonth] ?? 0;
		const prev = nowMonth > 0 ? (monthlySeconds[nowMonth - 1] ?? 0) : 0;
		if (prev <= 0 || cur <= 0) return null;
		return Math.round(((cur - prev) / prev) * 100);
	});

	async function loadDownloads() {
		if (!authStore.token) return;
		try {
			downloadStats = await apiRequest<DownloadStats>('/api/v1/stats/downloads?days=30');
		} catch {
			downloadStats = null;
		}
	}

	onMount(() => {
		void load('all');
		void loadDownloads();
	});
</script>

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

				<Button variant="outline" size="default" onclick={() => (reviewOpen = true)}>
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

		<StatsHeatmap {stats} />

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

	{#if downloadStats && downloadStats.total > 0}
		<section class="flex flex-col gap-4 border-t border-border pt-8">
			<div class="flex flex-wrap items-baseline justify-between gap-2">
				<h2 class="text-sm font-medium">{downloadLabels.title}</h2>
				<span class="font-mono text-xs text-muted-foreground tabular-nums">
					{downloadLabels.total}: {downloadStats.total} · {downloadLabels.completed}: {downloadStats.completed} ·
					{downloadLabels.failed}: {downloadStats.failed} · {downloadLabels.bytes}: {formatBytes(downloadStats.total_bytes)}
				</span>
			</div>
			<div class="grid gap-6 lg:grid-cols-2">
				<div class="flex flex-col gap-2.5">
					<h3 class="text-xs font-medium text-muted-foreground">{downloadLabels.topShows}</h3>
					{#each downloadStats.by_podcast.slice(0, 8) as show (show.podcast_id)}
						<div class="flex items-center justify-between gap-3">
							<a href={withBase(`/podcasts/${show.podcast_id}`)} class="truncate text-sm hover:underline">
								{show.title}
							</a>
							<span class="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
								{show.count} · {formatBytes(show.bytes)}
							</span>
						</div>
					{/each}
				</div>
				<div class="flex flex-col gap-2.5">
					<h3 class="text-xs font-medium text-muted-foreground">{downloadLabels.clients}</h3>
					{#each downloadStats.by_client.slice(0, 8) as client (client.client)}
						<div class="flex items-center justify-between gap-3">
							<span class="truncate font-mono text-xs">{client.client}</span>
							<span class="shrink-0 font-mono text-xs text-muted-foreground tabular-nums">
								{client.count} · {formatBytes(client.bytes)}
							</span>
						</div>
					{/each}
				</div>
			</div>
			<div class="overflow-x-auto border-y border-border">
				<Table.Root>
					<Table.Header>
						<Table.Row>
							<Table.Head>{t.stats.tableShow}</Table.Head>
							<Table.Head>{t.stats.tableEpisode}</Table.Head>
							<Table.Head>{t.stats.tableClient}</Table.Head>
							<Table.Head>{downloadLabels.status}</Table.Head>
							<Table.Head class="text-end">{downloadLabels.bytes}</Table.Head>
						</Table.Row>
					</Table.Header>
					<Table.Body>
						{#each downloadStats.recent as item (item.id)}
							<Table.Row>
								<Table.Cell class="max-w-44 truncate">{item.podcast_title ?? ''}</Table.Cell>
								<Table.Cell class="max-w-60 truncate text-muted-foreground">
									<a href={withBase(`/episodes/${item.episode_id}`)} class="hover:underline">
										{item.episode_title ?? `#${item.episode_id}`}
									</a>
								</Table.Cell>
								<Table.Cell class="font-mono text-xs text-muted-foreground">{item.client}</Table.Cell>
								<Table.Cell class="font-mono text-xs">{item.status}</Table.Cell>
								<Table.Cell class="text-end font-mono text-xs tabular-nums">{formatBytes(item.bytes)}</Table.Cell>
							</Table.Row>
						{/each}
					</Table.Body>
				</Table.Root>
			</div>
		</section>
	{/if}
</div>

<StatsYearReviewDialog bind:open={reviewOpen} {stats} {selectedScope} />
