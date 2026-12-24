<script lang="ts">
	import { toast } from 'svelte-sonner';
	import { Button } from '$lib/components/ui/button';
	import { Skeleton } from '$lib/components/ui/skeleton';
	import { messages, translateError } from '$lib/i18n/index.svelte';
	import {
		ApiClientError,
		apiRequest,
		type Episode,
		type EpisodeTranscript,
		type TranscriptResponse
	} from '$lib/api/client.svelte';
	import { seekEpisodeTo } from '$lib/stores/player.svelte';
	import { formatDuration } from '$lib/utils/format';
	import FileTextIcon from '@lucide/svelte/icons/file-text';

	let { episode }: { episode: Episode } = $props();

	const t = $derived(messages());
	const episodeId = $derived(episode.id);

	let transcript = $state<EpisodeTranscript | null>(null);
	let transcriptLoading = $state(false);
	let transcriptError = $state<string | null>(null);
	let transcribing = $state(false);

	async function loadTranscript(id: number) {
		transcriptLoading = true;
		transcriptError = null;
		try {
			const res = await apiRequest<TranscriptResponse>(`/api/v1/episodes/${id}/transcript`);
			if (episodeId === id) transcript = res.transcript;
		} catch (err) {
			transcriptError =
				err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
		} finally {
			transcriptLoading = false;
		}
	}

	async function transcribeEpisode() {
		const currentId = episodeId;
		transcribing = true;
		transcriptError = null;
		try {
			const res = await apiRequest<TranscriptResponse>(
				`/api/v1/episodes/${currentId}/transcribe`,
				{ method: 'POST' }
			);
			if (episodeId === currentId) transcript = res.transcript;
			toast(t.episode.transcriptReadyToast);
		} catch (err) {
			const message =
				err instanceof ApiClientError ? translateError(err.code) : t.errors.NETWORK_ERROR;
			transcriptError = message;
			toast.error(message);
		} finally {
			transcribing = false;
		}
	}

	$effect(() => {
		transcript = null;
		transcriptError = null;
		void loadTranscript(episodeId);
	});
</script>

<section class="flex max-w-3xl flex-col gap-3">
	<div class="flex flex-wrap items-center justify-between gap-2">
		<h2 class="text-sm font-medium text-muted-foreground">{t.episode.transcript}</h2>
		<Button
			size="sm"
			variant="outline"
			disabled={transcribing}
			onclick={() => void transcribeEpisode()}
		>
			<FileTextIcon data-icon="inline-start" />
			{transcribing ? t.episode.transcribing : t.episode.transcribe}
		</Button>
	</div>

	{#if transcriptLoading}
		<div class="flex flex-col gap-2">
			<Skeleton class="h-4 w-full" />
			<Skeleton class="h-4 w-5/6" />
			<Skeleton class="h-4 w-2/3" />
		</div>
	{:else if transcriptError}
		<p class="text-sm text-destructive">{transcriptError}</p>
	{:else if transcript && transcript.segments.length > 0}
		<div class="flex flex-col divide-y divide-border border-y border-border">
			{#each transcript.segments as segment, index (index)}
				<div class="flex items-start gap-3 py-3 [content-visibility:auto] [contain-intrinsic-size:auto_3.5rem]">
					<button
						type="button"
						onclick={() => seekEpisodeTo(episode, segment.start_time)}
						title={t.episode.jumpToTimestamp}
						class="shrink-0 rounded px-1 font-mono text-xs text-primary tabular-nums underline decoration-primary/40 underline-offset-2 hover:bg-muted"
					>
						{formatDuration(segment.start_time)}
					</button>
					<p class="whitespace-pre-wrap break-words text-sm leading-6 text-foreground/90">
						{segment.text}
					</p>
				</div>
			{/each}
		</div>
	{:else if transcript}
		<p class="whitespace-pre-wrap break-words text-sm leading-7 text-foreground/90">
			{transcript.content}
		</p>
	{:else}
		<p class="text-sm text-muted-foreground">{t.episode.noTranscript}</p>
	{/if}
</section>
