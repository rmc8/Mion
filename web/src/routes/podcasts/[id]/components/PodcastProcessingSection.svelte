<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Input } from '$lib/components/ui/input';
	import * as Select from '$lib/components/ui/select';
	import { Switch } from '$lib/components/ui/switch';
	import { i18n, messages, translateError } from '$lib/i18n/index.svelte';
	import { ApiClientError, apiRequest, type Podcast } from '$lib/api/client.svelte';
	import DownloadIcon from '@lucide/svelte/icons/download';

	let {
		podcast = $bindable(),
		onBackfillDone
	}: {
		podcast: Podcast;
		onBackfillDone: () => void | Promise<void>;
	} = $props();

	const t = $derived(messages());
	let backfilling = $state(false);
	const isYoutubePodcast = $derived(
		Boolean(
			podcast &&
				(podcast.rss_url.includes('youtube.com') ||
					podcast.rss_url.includes('youtu.be') ||
					podcast.rss_url.includes('youtube-nocookie.com'))
		)
	);

	const labels = $derived(
		i18n.locale === 'ja'
			? {
					title: 'フィード加工',
					mode: '処理モード',
					passThrough: 'そのまま配信',
					markChapters: '広告をチャプター扱い',
					cut: '広告をカット',
					processedOnly: '加工済みエピソードのみフィードに含める',
					skipSegments: '広告・ジングルのスキップ区間を使用',
					titleRegex: 'タイトル正規表現',
					descriptionRegex: '説明文正規表現',
					minAge: '最小経過日数',
					maxAge: '最大経過日数',
					saved: '加工設定を保存しました'
				}
			: {
					title: 'Feed processing',
					mode: 'Processing mode',
					passThrough: 'Pass through',
					markChapters: 'Mark as ad chapters',
					cut: 'Cut ads',
					processedOnly: 'Include only processed episodes in the feed',
					skipSegments: 'Use ad/jingle skip segments',
					titleRegex: 'Title include regex',
					descriptionRegex: 'Description include regex',
					minAge: 'Min age (days)',
					maxAge: 'Max age (days)',
					saved: 'Processing settings saved'
				}
	);

	async function updateProcessing(patch: Record<string, unknown>) {
		try {
			const updated = await apiRequest<{
				processing_mode: Podcast['processing_mode'];
				processed_feed_only: boolean;
				skip_segments_enabled: boolean;
				include_title_regex: string | null;
				include_description_regex: string | null;
				min_age_days: number | null;
				max_age_days: number | null;
			}>(`/api/v1/podcasts/${podcast.id}/processing`, {
				method: 'PATCH',
				body: JSON.stringify(patch)
			});
			podcast = {
				...podcast,
				processing_mode: updated.processing_mode,
				processed_feed_only: updated.processed_feed_only,
				skip_segments_enabled: updated.skip_segments_enabled,
				include_title_regex: updated.include_title_regex,
				include_description_regex: updated.include_description_regex,
				min_age_days: updated.min_age_days,
				max_age_days: updated.max_age_days
			};
			toast(labels.saved);
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		}
	}

	async function runYoutubeBackfill() {
		if (backfilling) return;
		backfilling = true;
		try {
			const result = await apiRequest<{ fetched: number; added: number }>(
				`/api/v1/podcasts/${podcast.id}/youtube/backfill?limit=50`,
				{ method: 'POST' }
			);
			toast(`${t.podcasts.backfillResult} (${result.fetched} / ${result.added})`);
			await onBackfillDone();
		} catch (err) {
			toast.error(err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR);
		} finally {
			backfilling = false;
		}
	}
</script>

<section class="flex max-w-lg flex-col gap-3 border-t border-border pt-4">
	<h3 class="text-sm font-medium">{labels.title}</h3>
	<div class="flex items-center justify-between gap-4 py-2">
		<span class="text-sm">{labels.mode}</span>
		<Select.Root
			type="single"
			value={podcast.processing_mode ?? 'pass_through'}
			onValueChange={(value) => {
				if (typeof value === 'string') {
					void updateProcessing({ processing_mode: value });
				}
			}}
		>
			<Select.Trigger class="w-56">
				{podcast.processing_mode === 'mark_as_ad_chapters'
					? labels.markChapters
					: podcast.processing_mode === 'cut'
						? labels.cut
						: labels.passThrough}
			</Select.Trigger>
			<Select.Content>
				<Select.Group>
					<Select.Item value="pass_through" label={labels.passThrough} />
					<Select.Item value="mark_as_ad_chapters" label={labels.markChapters} />
					<Select.Item value="cut" label={labels.cut} />
				</Select.Group>
			</Select.Content>
		</Select.Root>
	</div>
	<div class="flex items-center justify-between gap-4 py-2">
		<span class="text-sm">{labels.processedOnly}</span>
		<Switch
			checked={Boolean(podcast.processed_feed_only)}
			onCheckedChange={(checked) => void updateProcessing({ processed_feed_only: Boolean(checked) })}
		/>
	</div>
	<div class="flex items-center justify-between gap-4 py-2">
		<span class="text-sm">{labels.skipSegments}</span>
		<Switch
			checked={podcast.skip_segments_enabled !== false}
			onCheckedChange={(checked) =>
				void updateProcessing({ skip_segments_enabled: Boolean(checked) })}
		/>
	</div>
	<div class="flex items-center justify-between gap-4 py-2">
		<span class="text-sm">{labels.titleRegex}</span>
		<Input
			class="w-64"
			value={podcast.include_title_regex ?? ''}
			onchange={(event) =>
				void updateProcessing({
					include_title_regex: (event.currentTarget as HTMLInputElement).value
				})}
		/>
	</div>
	<div class="flex items-center justify-between gap-4 py-2">
		<span class="text-sm">{labels.descriptionRegex}</span>
		<Input
			class="w-64"
			value={podcast.include_description_regex ?? ''}
			onchange={(event) =>
				void updateProcessing({
					include_description_regex: (event.currentTarget as HTMLInputElement).value
				})}
		/>
	</div>
	<div class="flex items-center justify-between gap-4 py-2">
		<span class="text-sm">{labels.minAge}</span>
		<Input
			type="number"
			min="0"
			class="w-28 font-mono tabular-nums"
			value={podcast.min_age_days ?? ''}
			onchange={(event) => {
				const raw = (event.currentTarget as HTMLInputElement).value;
				void updateProcessing({ min_age_days: raw === '' ? 0 : Number(raw) });
			}}
		/>
	</div>
	<div class="flex items-center justify-between gap-4 py-2">
		<span class="text-sm">{labels.maxAge}</span>
		<Input
			type="number"
			min="0"
			class="w-28 font-mono tabular-nums"
			value={podcast.max_age_days ?? ''}
			onchange={(event) => {
				const raw = (event.currentTarget as HTMLInputElement).value;
				void updateProcessing({ max_age_days: raw === '' ? 0 : Number(raw) });
			}}
		/>
	</div>
	{#if isYoutubePodcast}
		<div class="flex flex-wrap items-center justify-between gap-3 border-t border-border py-3">
			<div class="flex flex-col gap-0.5">
				<span class="text-sm">{t.podcasts.backfillTitle}</span>
				<span class="text-xs text-muted-foreground">{t.podcasts.backfillDescription}</span>
			</div>
			<Button size="sm" variant="outline" disabled={backfilling} onclick={() => void runYoutubeBackfill()}>
				<DownloadIcon data-icon="inline-start" class={backfilling ? 'animate-pulse' : ''} />
				{backfilling ? t.podcasts.backfillFetching : t.podcasts.backfillButton}
			</Button>
		</div>
	{/if}
</section>
