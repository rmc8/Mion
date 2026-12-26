<script lang="ts">
	import { i18n, messages } from '$lib/i18n/index.svelte';
	import * as Empty from '$lib/components/ui/empty';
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

	function formatBody(item: PushHistoryItem): string {
		const body = item.body ?? '';
		if (item.kind === 'test') return t.notifications.testNotification;
		const single = /^New episode: (.+)$/.exec(body);
		if (single) return `${t.settings.webhookEventNewEpisode}: ${single[1]}`;
		const many = /^(\d+) new episodes$/.exec(body);
		if (many) return `${many[1]} ${t.notifications.newEpisodes}`;
		return body;
	}
</script>

<div class="flex flex-col gap-3">
	<span class="text-sm font-medium">{t.notifications.history}</span>
	{#if loading}
		<p class="text-xs text-muted-foreground">{t.common.loading}</p>
	{:else if history.length === 0}
		<Empty.Root class="border-0 p-4">
			<Empty.Header>
				<Empty.Title>{t.notifications.historyEmpty}</Empty.Title>
			</Empty.Header>
		</Empty.Root>
	{:else}
		<ul class="flex flex-col gap-3">
			{#each history as item (item.id)}
				<li class="flex gap-3">
					<span
						class="mt-1.5 size-1.5 shrink-0 rounded-full bg-muted-foreground/35"
						aria-hidden="true"
					></span>
					<div class="flex min-w-0 flex-1 flex-col gap-0.5">
						<div class="flex items-start justify-between gap-3">
							<span class="min-w-0 truncate text-sm font-medium">{item.title}</span>
							<span class="shrink-0 text-xs text-muted-foreground tabular-nums">
								{formatTimestamp(item.created_at)}
							</span>
						</div>
						{#if item.body}
							<span class="text-xs text-muted-foreground">{formatBody(item)}</span>
						{/if}
						<span class="font-mono text-xs text-muted-foreground tabular-nums">
							{t.notifications.delivered}: {item.delivered} · {t.notifications.failed}: {item.failed}
						</span>
					</div>
				</li>
			{/each}
		</ul>
	{/if}
</div>
