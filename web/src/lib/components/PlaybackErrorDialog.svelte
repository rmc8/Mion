<script lang="ts">
	import { toast } from 'svelte-sonner';
	import * as Dialog from '$lib/components/ui/dialog';
	import { Button } from '$lib/components/ui/button';
	import { messages } from '$lib/i18n/index.svelte';
	import { playbackErrorKey } from '$lib/playback-error';
	import { playEpisode, player, retryPlayback } from '$lib/stores/player.svelte';
	import { clearPlaybackError, playbackError } from '$lib/stores/playback-error.svelte';
	import {
		canUseOfflineStorage,
		downloadEpisodeOffline,
		isEpisodeOffline
	} from '$lib/offline/downloads.svelte';
	import { openEpisodeInExternalPlayer } from '$lib/external-player';
	import RefreshCwIcon from '@lucide/svelte/icons/refresh-cw';
	import DownloadIcon from '@lucide/svelte/icons/download';
	import ExternalLinkIcon from '@lucide/svelte/icons/external-link';

	const t = $derived(messages());
	const error = $derived(playbackError.current);
	const errorMessage = $derived.by(() => {
		if (!error) return '';
		const messagesByKey = t.player as unknown as Record<string, string>;
		return messagesByKey[playbackErrorKey(error.kind)] ?? '';
	});
	const errorHost = $derived.by(() => {
		if (!error) return '';
		try {
			return new URL(error.url).host;
		} catch {
			return error.url;
		}
	});

	async function downloadAndPlay() {
		const currentError = playbackError.current;
		if (!currentError) return;
		if (!canUseOfflineStorage()) {
			toast.error(t.episode.offlineRequiresHttps);
			return;
		}
		const savedPosition = player.position;
		const ok = await downloadEpisodeOffline(currentError.episode);
		if (ok) {
			clearPlaybackError();
			playEpisode(currentError.episode, savedPosition);
		} else {
			toast.error(t.episode.offlineFailedToast);
		}
	}

	async function openExternal() {
		const currentError = playbackError.current;
		if (!currentError) return;
		try {
			await openEpisodeInExternalPlayer(currentError.episode.id);
			clearPlaybackError();
		} catch {
			toast.error(t.errors.NETWORK_ERROR);
		}
	}
</script>

<Dialog.Root open={error !== null} onOpenChange={(open) => !open && clearPlaybackError()}>
	<Dialog.Content class="sm:max-w-md">
		<Dialog.Header>
			<Dialog.Title>{t.player.playbackErrorTitle}</Dialog.Title>
			<Dialog.Description>{errorMessage}</Dialog.Description>
		</Dialog.Header>
		{#if error}
			<div class="flex flex-col gap-2 text-xs text-muted-foreground">
				<span class="font-medium text-foreground">{error.episode.title}</span>
				<span class="break-all font-mono">{errorHost}</span>
			</div>
		{/if}
		<Dialog.Footer class="flex-wrap gap-2">
			<Button variant="outline" size="sm" onclick={() => clearPlaybackError()}>
				{t.common.cancel}
			</Button>
			{#if playbackError.current}
				<Button
					variant="outline"
					size="sm"
					disabled={isEpisodeOffline(playbackError.current.episode.id)}
					onclick={() => void downloadAndPlay()}
				>
					<DownloadIcon data-icon="inline-start" />
					{t.player.downloadAndPlay}
				</Button>
				<Button variant="outline" size="sm" onclick={() => void openExternal()}>
					<ExternalLinkIcon data-icon="inline-start" />
					{t.episode.openExternal}
				</Button>
				<Button size="sm" onclick={retryPlayback}>
					<RefreshCwIcon data-icon="inline-start" />
					{t.common.retry}
				</Button>
			{/if}
		</Dialog.Footer>
	</Dialog.Content>
</Dialog.Root>
