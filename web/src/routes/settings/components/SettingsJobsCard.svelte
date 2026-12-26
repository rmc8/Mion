<script lang="ts">
	import { Badge } from '$lib/components/ui/badge';
	import { Button } from '$lib/components/ui/button';
	import type { DownloadJob } from '$lib/api/client.svelte';
	import { i18n } from '$lib/i18n/index.svelte';
	import { formatBytes } from '$lib/utils/format';

	let {
		jobs,
		title,
		emptyLabel,
		runningLabel,
		completedLabel,
		failedLabel,
		onCancel,
		onClear
	}: {
		jobs: DownloadJob[];
		title: string;
		emptyLabel: string;
		runningLabel: string;
		completedLabel: string;
		failedLabel: string;
		onCancel?: (job: DownloadJob) => void;
		onClear?: () => void;
	} = $props();

	const cancelLabel = $derived(i18n.locale === 'ja' ? 'キャンセル' : 'Cancel');
	const clearLabel = $derived(i18n.locale === 'ja' ? '完了分をクリア' : 'Clear finished');
</script>

<section class="rounded-xl border border-border bg-card">
	<div class="flex items-center justify-between gap-2 border-b border-border px-4 py-3">
		<h3 class="text-sm font-medium">{title}</h3>
		{#if onClear && jobs.length > 0}
			<Button variant="ghost" size="sm" onclick={onClear}>{clearLabel}</Button>
		{/if}
	</div>
	{#if jobs.length === 0}
		<p class="px-4 py-3 text-sm text-muted-foreground">{emptyLabel}</p>
	{:else}
		<ul class="divide-y divide-border">
			{#each jobs.slice(0, 8) as job (job.id)}
				<li class="flex flex-col gap-1.5 px-4 py-2.5 text-sm">
					<div class="flex items-center justify-between gap-3">
						<span class="truncate font-medium">{job.title}</span>
						<div class="flex shrink-0 items-center gap-1.5">
							<Badge
								variant={job.status === 'failed' || job.status === 'cancelled'
									? 'destructive'
									: 'secondary'}
							>
								{job.status === 'running'
									? runningLabel
									: job.status === 'completed'
										? completedLabel
										: job.status === 'cancelled'
											? cancelLabel
											: failedLabel}
							</Badge>
							{#if job.status === 'running' && onCancel}
								<Button size="sm" variant="ghost" onclick={() => onCancel(job)}>
									{cancelLabel}
								</Button>
							{/if}
						</div>
					</div>
					{#if job.status === 'running' && job.total_bytes > 0}
						<div class="h-1.5 overflow-hidden rounded-full bg-secondary">
							<div
								class="h-full rounded-full bg-primary"
								style={`width: ${Math.min(100, Math.round((job.received_bytes / job.total_bytes) * 100))}%`}
							></div>
						</div>
						<span class="font-mono text-xs text-muted-foreground tabular-nums">
							{formatBytes(job.received_bytes)} / {formatBytes(job.total_bytes)}
						</span>
					{:else if job.error}
						<span class="text-xs text-destructive">{job.error}</span>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</section>
