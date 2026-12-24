<script lang="ts">
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import type { StatsOverview } from '$lib/api/client.svelte';
	import { formatHumanDuration } from '$lib/utils/format';

	let { stats }: { stats: StatsOverview } = $props();

	interface HeatmapCell {
		date: string;
		seconds: number;
		sessions: number;
		level: 0 | 1 | 2 | 3 | 4;
		inYear: boolean;
	}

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
	const monthLabels = $derived.by(() => {
		const fmt = new Intl.DateTimeFormat(intlLocale, { month: 'short' });
		return Array.from({ length: 12 }, (_, i) => fmt.format(new Date(2024, i, 1)));
	});

	const heatmapWeeks = $derived.by(() => {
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

	function heatmapMonthLabel(week: HeatmapCell[]): string {
		const first = week.find((c) => c.inYear && c.date.endsWith('-01'));
		if (!first) return '';
		const monthIdx = Number(first.date.slice(5, 7)) - 1;
		return monthLabels[monthIdx] ?? '';
	}
</script>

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
