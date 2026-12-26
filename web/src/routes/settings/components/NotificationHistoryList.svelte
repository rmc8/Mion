<script lang="ts">
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import type { PushHistoryItem } from '$lib/api/client.svelte';

	let { history, loading }: { history: PushHistoryItem[]; loading: boolean } = $props();
	const t = $derived(messages());

	function formatTimestamp(seconds: number): string {
		const locale =
			i18n.locale === 'ja'
				? 'ja-JP'
				: i18n.locale === 'zh-Hans'
					? 'zh-CN'
					: i18n.locale === 'zh-Hant'
						? 'zh-TW'
						: i18n.locale;
		return new Intl.DateTimeFormat(locale, { dateStyle: 'medium', timeStyle: 'short' }).format(
			new Date(seconds * 1000)
		);
	}
</script>

<div class="flex flex-col gap-2 px-4 py-4">
	<span class="text-sm font-medium">{t.notifications.history}</span>
	{#if loading}
		<p class="text-xs text-muted-foreground">{t.common.loading}</p>
	{:else if history.length === 0}
		<p class="text-xs text-muted-foreground">{t.notifications.historyEmpty}</p>
	{:else}
		<ul class="flex flex-col divide-y divide-border">
			{#each history as item (item.id)}
				<li class="flex flex-col gap-0.5 py-2">
					<div class="flex items-start justify-between gap-3">
						<span class="min-w-0 truncate text-sm font-medium">{item.title}</span>
						<span class="shrink-0 text-[11px] text-muted-foreground tabular-nums">
							{formatTimestamp(item.created_at)}
						</span>
					</div>
					{#if item.body}
						<span class="text-xs text-muted-foreground">{item.body}</span>
					{/if}
					<span class="font-mono text-[11px] text-muted-foreground tabular-nums">
						{t.notifications.delivered}: {item.delivered} · {t.notifications.failed}: {item.failed}
					</span>
				</li>
			{/each}
		</ul>
	{/if}
</div>
