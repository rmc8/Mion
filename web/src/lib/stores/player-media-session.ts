import type { Episode } from '$lib/api/client.svelte';

export interface MediaSessionHandlers {
	togglePlay(): void;
	skipBy(deltaSeconds: number): void;
	playNextInQueue(): Promise<boolean>;
}

export function updateMediaSession(episode: Episode, handlers: MediaSessionHandlers): void {
	if (typeof navigator === 'undefined' || !('mediaSession' in navigator)) return;
	navigator.mediaSession.metadata = new MediaMetadata({
		title: episode.title,
		artist: episode.podcast_title ?? undefined,
		artwork: episode.image_url ? [{ src: episode.image_url }] : [{ src: '/mion.svg' }]
	});
	navigator.mediaSession.setActionHandler('play', () => handlers.togglePlay());
	navigator.mediaSession.setActionHandler('pause', () => handlers.togglePlay());
	navigator.mediaSession.setActionHandler('seekbackward', () => handlers.skipBy(-15));
	navigator.mediaSession.setActionHandler('seekforward', () => handlers.skipBy(30));
	navigator.mediaSession.setActionHandler('nexttrack', () => {
		void handlers.playNextInQueue();
	});
}
