import { apiRequest, type Episode, type QueueResponse } from '$lib/api/client.svelte';
import { getOfflineAudioUrl } from '$lib/offline/downloads.svelte';
import {
	enqueueProgressUpdate,
	flushQueuedProgress,
	type QueuedProgressUpdate
} from '$lib/offline/progress-queue';

export const player = $state<{
	current: Episode | null;
	playing: boolean;
	position: number;
	duration: number;
	speed: number;
	autoPlay: boolean;
}>({
	current: null,
	playing: false,
	position: 0,
	duration: 0,
	speed: 1.0,
	autoPlay: true
});

let audioEl: HTMLAudioElement | null = null;
let activeBlobUrl: string | null = null;
let lastFlushedAt = 0;
let listenedSinceFlush = 0;
let lastTickMs = 0;

function revokeActiveBlobUrl() {
	if (activeBlobUrl) {
		URL.revokeObjectURL(activeBlobUrl);
		activeBlobUrl = null;
	}
}

export function attachAudio(element: HTMLAudioElement) {
	audioEl = element;
	audioEl.playbackRate = player.speed;
}

export function playEpisode(episode: Episode, startAt = 0) {
	player.current = episode;
	player.position = startAt;
	player.duration = episode.duration_seconds ?? 0;
	lastTickMs = Date.now();
	listenedSinceFlush = 0;

	if (!audioEl) return;
	const targetId = episode.id;
	void (async () => {
		const localUrl = await getOfflineAudioUrl(targetId);
		if (player.current?.id !== targetId || !audioEl) {
			if (localUrl) URL.revokeObjectURL(localUrl);
			return;
		}
		revokeActiveBlobUrl();
		if (localUrl) activeBlobUrl = localUrl;

		// Reuse the same <audio> element so iOS Safari keeps playback context across track switches.
		audioEl.src = localUrl ?? episode.audio_url;
		audioEl.currentTime = startAt;
		audioEl.playbackRate = player.speed;
		try {
			await audioEl.play();
		} catch {
			player.playing = false;
		}
	})();
	updateMediaSession(episode);
}

export function togglePlay() {
	if (!audioEl || !player.current) return;
	if (audioEl.paused) {
		lastTickMs = Date.now();
		void audioEl.play();
	} else {
		audioEl.pause();
		void flushProgress(false);
	}
}

export function seekTo(seconds: number) {
	if (!audioEl) return;
	const clamped = Math.max(0, Math.min(seconds, player.duration || seconds));
	audioEl.currentTime = clamped;
	player.position = clamped;
}

export function seekEpisodeTo(episode: Episode, seconds: number) {
	if (player.current?.id === episode.id) {
		seekTo(seconds);
		if (audioEl?.paused) {
			lastTickMs = Date.now();
			void audioEl.play().catch(() => {
				player.playing = false;
			});
		}
		return;
	}
	playEpisode(episode, seconds);
}

export function skipBy(deltaSeconds: number) {
	seekTo(player.position + deltaSeconds);
}

export function setSpeed(rate: number) {
	player.speed = rate;
	if (audioEl) audioEl.playbackRate = rate;
}

export function handleTimeUpdate() {
	if (!audioEl) return;
	player.position = audioEl.currentTime;
	if (Number.isFinite(audioEl.duration) && audioEl.duration > 0) {
		player.duration = audioEl.duration;
	}

	const now = Date.now();
	if (player.playing && lastTickMs > 0) {
		const elapsed = (now - lastTickMs) / 1000;
		if (elapsed > 0 && elapsed < 5) {
			listenedSinceFlush += elapsed * player.speed;
		}
	}
	lastTickMs = now;

	if (now - lastFlushedAt > 15_000) {
		void flushProgress(false);
	}
}

export async function handleEnded() {
	player.playing = false;
	await flushProgress(true);
	if (!player.autoPlay) return;

	try {
		const queue = await apiRequest<QueueResponse>('/api/v1/queue');
		const next = queue.items[0];
		if (next) {
			playEpisode(next.episode, next.playback_position_seconds);
		}
	} catch {
		// keep silent when offline or unauthenticated
	}
}

async function sendProgressBatch(updates: QueuedProgressUpdate[]): Promise<boolean> {
	try {
		await apiRequest('/api/v1/progress', {
			method: 'POST',
			body: JSON.stringify({
				sent_at: Date.now(),
				client: 'web',
				updates
			})
		});
		return true;
	} catch {
		return false;
	}
}

export async function syncOfflineProgress(): Promise<number> {
	return flushQueuedProgress(sendProgressBatch);
}

export async function flushProgress(finished: boolean) {
	if (!player.current) return;
	const now = Date.now();
	lastFlushedAt = now;
	const listened = listenedSinceFlush;
	const speedSaved = player.speed > 1 ? listened * (1 - 1 / player.speed) : 0;
	listenedSinceFlush = 0;

	const update: QueuedProgressUpdate = {
		episode_id: player.current.id,
		position: player.position,
		at: now,
		listened,
		duration: player.duration || null,
		finished,
		speed_saved: speedSaved
	};

	const sent = await sendProgressBatch([update]);
	if (!sent) {
		await enqueueProgressUpdate(update);
	}
}

function updateMediaSession(episode: Episode) {
	if (typeof navigator === 'undefined' || !('mediaSession' in navigator)) return;
	navigator.mediaSession.metadata = new MediaMetadata({
		title: episode.title,
		artwork: episode.image_url ? [{ src: episode.image_url }] : [{ src: '/mion.svg' }]
	});
	navigator.mediaSession.setActionHandler('play', togglePlay);
	navigator.mediaSession.setActionHandler('pause', togglePlay);
	navigator.mediaSession.setActionHandler('seekbackward', () => skipBy(-15));
	navigator.mediaSession.setActionHandler('seekforward', () => skipBy(30));
}
