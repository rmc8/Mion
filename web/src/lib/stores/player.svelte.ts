import {
	apiRequest,
	type ChapterItem,
	type ChaptersResponse,
	type Episode,
	type QueueResponse,
	type SkipSegment,
	type SkipSegmentsResponse
} from '$lib/api/client.svelte';
import { getOfflineAudioUrl } from '$lib/offline/downloads.svelte';
import { withBase } from '$lib/api/base';
import { broadcastSync } from '$lib/realtime.svelte';
import { isYoutubeMediaType } from '$lib/media';
import {
	enqueueProgressUpdate,
	flushQueuedProgress,
	type QueuedProgressUpdate
} from '$lib/offline/progress-queue';
import {
	DEFAULT_PLAYER_PREFS,
	PLAYBACK_SPEEDS,
	calculateSpeedSaved,
	listenedIncrement,
	normalizeSpeed,
	resolvePlaybackSpeed,
	normalizeVolume,
	parsePlayerPrefs,
	resumePosition,
	sleepRemainingSeconds,
	stepSpeedValue,
	type PlayerPrefs
} from './player-logic';

export { PLAYBACK_SPEEDS };

const PREFS_KEY = 'mion-player-prefs';
const LAST_PLAYED_KEY = 'mion-last-played';

interface LastPlayedSnapshot {
	episode: Episode;
	position: number;
	duration: number;
}

function loadLastPlayed(): LastPlayedSnapshot | null {
	if (typeof window === 'undefined') return null;
	try {
		const raw = localStorage.getItem(LAST_PLAYED_KEY);
		if (!raw) return null;
		const parsed = JSON.parse(raw) as Partial<LastPlayedSnapshot>;
		if (!parsed.episode || typeof parsed.episode.id !== 'number') return null;
		return {
			episode: parsed.episode,
			position: typeof parsed.position === 'number' && parsed.position >= 0 ? parsed.position : 0,
			duration: typeof parsed.duration === 'number' && parsed.duration > 0 ? parsed.duration : (parsed.episode.duration_seconds ?? 0)
		};
	} catch {
		return null;
	}
}

function saveLastPlayed() {
	if (typeof window === 'undefined' || !player.current) return;
	try {
		const snapshot: LastPlayedSnapshot = {
			episode: player.current,
			position: player.position,
			duration: player.duration
		};
		localStorage.setItem(LAST_PLAYED_KEY, JSON.stringify(snapshot));
	} catch {
		// ignore storage errors
	}
}

function loadPrefs(): PlayerPrefs {
	if (typeof window === 'undefined') return { ...DEFAULT_PLAYER_PREFS };
	try {
		return parsePlayerPrefs(localStorage.getItem(PREFS_KEY));
	} catch {
		return { ...DEFAULT_PLAYER_PREFS };
	}
}

function savePrefs() {
	if (typeof window === 'undefined') return;
	try {
		const prefs: PlayerPrefs = {
			speed: defaultSpeed,
			volume: player.volume,
			muted: player.muted,
			autoPlay: player.autoPlay,
			showRemaining: player.showRemaining,
			voiceBoost: player.voiceBoost,
			skipAds: player.skipAds,
			skipBackSeconds: player.skipBackSeconds,
			skipForwardSeconds: player.skipForwardSeconds,
			autoCompleteRemainingSeconds: player.autoCompleteRemainingSeconds,
			defaultSkipIntroSeconds: player.defaultSkipIntroSeconds,
			defaultSkipOutroSeconds: player.defaultSkipOutroSeconds
		};
		localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
	} catch {
		// ignore storage errors
	}
}

export function setSkipSeconds(back: number, forward: number) {
	player.skipBackSeconds = Math.max(5, Math.min(120, back));
	player.skipForwardSeconds = Math.max(5, Math.min(120, forward));
	savePrefs();
}

export function setAutoCompleteRemaining(seconds: number) {
	player.autoCompleteRemainingSeconds = Math.max(0, Math.min(300, seconds));
	savePrefs();
}

export function setDefaultSkipIntroOutro(intro: number, outro: number) {
	player.defaultSkipIntroSeconds = Math.max(0, Math.min(600, intro));
	player.defaultSkipOutroSeconds = Math.max(0, Math.min(600, outro));
	savePrefs();
}

export type SleepTimerMode = 'off' | 'duration' | 'end_of_episode';

const initialPrefs = loadPrefs();
const initialLastPlayed = loadLastPlayed();
let defaultSpeed = initialPrefs.speed;

// PLAYBACK_SPEEDS is re-exported from ./player-logic above.

export const player = $state<{
	current: Episode | null;
	playing: boolean;
	position: number;
	duration: number;
	speed: number;
	volume: number;
	muted: boolean;
	autoPlay: boolean;
	showRemaining: boolean;
	voiceBoost: boolean;
	skipAds: boolean;
	skipBackSeconds: number;
	skipForwardSeconds: number;
	autoCompleteRemainingSeconds: number;
	defaultSkipIntroSeconds: number;
	defaultSkipOutroSeconds: number;
	playingFromOffline: boolean;
	chapters: ChapterItem[];
	skipSegments: SkipSegment[];
	sleepMode: SleepTimerMode;
	sleepRemainingSeconds: number;
	casting: boolean;
}>({
	current: initialLastPlayed?.episode ?? null,
	playing: false,
	position: initialLastPlayed?.position ?? 0,
	duration: initialLastPlayed?.duration ?? 0,
	speed: initialPrefs.speed,
	volume: initialPrefs.volume,
	muted: initialPrefs.muted,
	autoPlay: initialPrefs.autoPlay,
	showRemaining: initialPrefs.showRemaining,
	voiceBoost: initialPrefs.voiceBoost,
	skipAds: initialPrefs.skipAds,
	skipBackSeconds: initialPrefs.skipBackSeconds,
	skipForwardSeconds: initialPrefs.skipForwardSeconds,
	autoCompleteRemainingSeconds: initialPrefs.autoCompleteRemainingSeconds,
	defaultSkipIntroSeconds: initialPrefs.defaultSkipIntroSeconds,
	defaultSkipOutroSeconds: initialPrefs.defaultSkipOutroSeconds,
	playingFromOffline: false,
	chapters: [],
	skipSegments: [],
	sleepMode: 'off',
	sleepRemainingSeconds: 0,
	casting: false
});

let audioEl: HTMLMediaElement | null = null;

export interface CastController {
	play(): void;
	pause(): void;
	seek(seconds: number): void;
	stop(): void;
}

let castController: CastController | null = null;

export function registerCastController(controller: CastController | null) {
	castController = controller;
}

export function setCasting(value: boolean) {
	player.casting = value;
}

export function pauseLocalAudio() {
	audioEl?.pause();
}
let audioCtx: AudioContext | null = null;
let sourceNode: MediaElementAudioSourceNode | null = null;
let compressorNode: DynamicsCompressorNode | null = null;
let boostGainNode: GainNode | null = null;
let activeBlobUrl: string | null = null;
let lastFlushedAt = 0;
let listenedSinceFlush = 0;
let lastTickMs = 0;
let sleepEndsAtMs: number | null = null;
let sleepInterval: ReturnType<typeof setInterval> | null = null;

function revokeActiveBlobUrl() {
	if (activeBlobUrl) {
		URL.revokeObjectURL(activeBlobUrl);
		activeBlobUrl = null;
	}
}

function stopSleepInterval() {
	if (sleepInterval !== null) {
		clearInterval(sleepInterval);
		sleepInterval = null;
	}
}

if (typeof window !== 'undefined') {
	window.addEventListener('mion-remote-playback', () => {
		if (player.playing) {
			audioEl?.pause();
			player.playing = false;
		}
	});
}

export function attachAudio(element: HTMLMediaElement) {
	audioEl = element;
	audioEl.playbackRate = player.speed;
	audioEl.volume = player.volume;
	audioEl.muted = player.muted;
}

function isSameOriginOrBlob(src: string): boolean {
	if (!src || typeof window === 'undefined') return false;
	if (src.startsWith('blob:') || src.startsWith('/')) return true;
	try {
		return new URL(src).origin === window.location.origin;
	} catch {
		return false;
	}
}

function applyVoiceBoostGraph(): boolean {
	if (!audioEl) return false;
	// Calling createMediaElementSource on a cross-origin stream without CORS headers
	// silences or stalls audio in browsers; only route same-origin / offline blob audio.
	if (!audioCtx && !isSameOriginOrBlob(audioEl.currentSrc || audioEl.src)) {
		return false;
	}
	try {
		if (!audioCtx && typeof AudioContext !== 'undefined') {
			audioCtx = new AudioContext();
			sourceNode = audioCtx.createMediaElementSource(audioEl);
			compressorNode = audioCtx.createDynamicsCompressor();
			compressorNode.threshold.value = -24;
			compressorNode.knee.value = 18;
			compressorNode.ratio.value = 4;
			compressorNode.attack.value = 0.005;
			compressorNode.release.value = 0.15;
			boostGainNode = audioCtx.createGain();
			boostGainNode.gain.value = 1.0;

			sourceNode.connect(compressorNode);
			compressorNode.connect(boostGainNode);
			boostGainNode.connect(audioCtx.destination);
		}
		if (audioCtx?.state === 'suspended') {
			void audioCtx.resume();
		}
		if (compressorNode && boostGainNode) {
			const canBoost = player.voiceBoost && isSameOriginOrBlob(audioEl.currentSrc || audioEl.src);
			compressorNode.ratio.value = canBoost ? 5 : 1;
			compressorNode.threshold.value = canBoost ? -26 : 0;
			boostGainNode.gain.value = canBoost ? 1.55 : 1.0;
		}
		return true;
	} catch {
		return false;
	}
}

export function toggleVoiceBoost(): boolean {
	const next = !player.voiceBoost;
	if (next && audioEl && !audioCtx && !isSameOriginOrBlob(audioEl.currentSrc || audioEl.src)) {
		return false;
	}
	player.voiceBoost = next;
	applyVoiceBoostGraph();
	savePrefs();
	return true;
}

async function fetchChaptersForEpisode(episodeId: number) {
	try {
		const res = await apiRequest<ChaptersResponse>(`/api/v1/episodes/${episodeId}/chapters`);
		if (player.current?.id === episodeId) {
			player.chapters = res.chapters;
		}
	} catch {
		if (player.current?.id === episodeId) {
			player.chapters = [];
		}
	}
}

async function fetchSkipSegmentsForEpisode(episodeId: number) {
	try {
		const res = await apiRequest<SkipSegmentsResponse>(`/api/v1/episodes/${episodeId}/skip-segments`);
		if (player.current?.id === episodeId) {
			player.skipSegments = res.segments;
		}
	} catch {
		if (player.current?.id === episodeId) {
			player.skipSegments = [];
		}
	}
}

export function playEpisode(episode: Episode, startAt?: number) {
	if (isYoutubeMediaType(episode.media_type)) {
		if (typeof window !== 'undefined') {
			window.open(episode.audio_url, '_blank', 'noopener,noreferrer');
		}
		return;
	}
	if (player.casting) {
		castController?.stop();
		setCasting(false);
	}
	const resumeAt = resumePosition(episode, startAt);
	broadcastSync('playback', { episode_id: episode.id, playing: true });
	player.current = episode;
	player.speed = resolvePlaybackSpeed(episode.podcast_speed, defaultSpeed);
	player.position = resumeAt;
	player.duration = episode.duration_seconds ?? 0;
	player.chapters = [];
	player.skipSegments = [];
	lastTickMs = Date.now();
	listenedSinceFlush = 0;

	void fetchChaptersForEpisode(episode.id);
	if (player.skipAds) {
		void fetchSkipSegmentsForEpisode(episode.id);
	}

	if (!audioEl) return;
	const targetId = episode.id;
	void (async () => {
		const localUrl = await getOfflineAudioUrl(targetId);
		if (player.current?.id !== targetId || !audioEl) {
			if (localUrl) URL.revokeObjectURL(localUrl);
			return;
		}
		revokeActiveBlobUrl();
		if (localUrl) {
			activeBlobUrl = localUrl;
			player.playingFromOffline = true;
		} else {
			player.playingFromOffline = false;
		}

		// Reuse the same <audio> element so iOS Safari keeps playback context across track switches.
		const remoteUrl = episode.audio_url.startsWith('local://')
			? withBase(`/media/episodes/${episode.id}`)
			: episode.audio_url;
		audioEl.src = localUrl ?? remoteUrl;
		if (resumeAt > 0) {
			audioEl.currentTime = resumeAt;
		}
		audioEl.playbackRate = player.speed;
		audioEl.volume = player.volume;
		audioEl.muted = player.muted;
		if (player.voiceBoost) {
			applyVoiceBoostGraph();
		}
		saveLastPlayed();
		try {
			await audioEl.play();
		} catch {
			player.playing = false;
		}
	})();
	updateMediaSession(episode);
}

export function togglePlay() {
	if (player.casting) {
		if (!castController) return;
		if (player.playing) castController.pause();
		else castController.play();
		return;
	}
	if (!audioEl || !player.current) return;
	// If restored from localStorage after a hard reload, lazily load audio before playing.
	if (!audioEl.src) {
		playEpisode(player.current, player.position);
		return;
	}
	if (audioEl.paused) {
		lastTickMs = Date.now();
		void audioEl.play();
	} else {
		audioEl.pause();
		saveLastPlayed();
		void flushProgress(false);
	}
}

export function seekTo(seconds: number) {
	const clamped = Math.max(0, Math.min(seconds, player.duration || seconds));
	if (player.casting) {
		castController?.seek(clamped);
		player.position = clamped;
		return;
	}
	if (!audioEl) return;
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
	const clamped = normalizeSpeed(rate);
	defaultSpeed = clamped;
	player.speed = clamped;
	if (audioEl) audioEl.playbackRate = clamped;
	savePrefs();
}

export function stepSpeed(direction: -1 | 1) {
	setSpeed(stepSpeedValue(player.speed, direction));
}

export function setVolume(value: number) {
	const clamped = normalizeVolume(value);
	player.volume = clamped;
	if (clamped > 0 && player.muted) {
		player.muted = false;
	}
	if (audioEl) {
		audioEl.volume = clamped;
		audioEl.muted = player.muted;
	}
	savePrefs();
}

export function toggleMute() {
	player.muted = !player.muted;
	if (audioEl) audioEl.muted = player.muted;
	savePrefs();
}

export function toggleAutoPlay() {
	player.autoPlay = !player.autoPlay;
	savePrefs();
}

export function toggleShowRemaining() {
	player.showRemaining = !player.showRemaining;
	savePrefs();
}

export function toggleSkipAds() {
	player.skipAds = !player.skipAds;
	if (player.skipAds && player.current && player.skipSegments.length === 0) {
		void fetchSkipSegmentsForEpisode(player.current.id);
	}
	savePrefs();
}

export function setSleepTimerMinutes(minutes: number) {
	stopSleepInterval();
	if (minutes <= 0) {
		clearSleepTimer();
		return;
	}
	sleepEndsAtMs = Date.now() + minutes * 60_000;
	player.sleepMode = 'duration';
	player.sleepRemainingSeconds = minutes * 60;
	sleepInterval = setInterval(() => {
		if (sleepEndsAtMs === null) {
			stopSleepInterval();
			return;
		}
		const remaining = sleepRemainingSeconds(sleepEndsAtMs, Date.now());
		player.sleepRemainingSeconds = remaining;
		if (remaining <= 0) {
			clearSleepTimer();
			if (audioEl && !audioEl.paused) {
				audioEl.pause();
				void flushProgress(false);
			}
		}
	}, 1000);
}

export function setSleepEndOfEpisode() {
	stopSleepInterval();
	sleepEndsAtMs = null;
	player.sleepMode = 'end_of_episode';
	player.sleepRemainingSeconds = 0;
}

export function clearSleepTimer() {
	stopSleepInterval();
	sleepEndsAtMs = null;
	player.sleepMode = 'off';
	player.sleepRemainingSeconds = 0;
}

export async function playNextInQueue(): Promise<boolean> {
	try {
		const queue = await apiRequest<QueueResponse>('/api/v1/queue');
		const next = queue.items.find((item) => item.episode.id !== player.current?.id) ?? queue.items[0];
		if (next) {
			playEpisode(next.episode, next.playback_position_seconds);
			return true;
		}
		return false;
	} catch {
		return false;
	}
}

export function handleTimeUpdate() {
	if (!audioEl) return;
	player.position = audioEl.currentTime;
	if (Number.isFinite(audioEl.duration) && audioEl.duration > 0) {
		player.duration = audioEl.duration;
	}

	if (player.skipAds && player.skipSegments.length > 0) {
		const segment = player.skipSegments.find(
			(item) => player.position >= item.start_time && player.position < item.end_time - 0.25
		);
		if (segment) {
			audioEl.currentTime = segment.end_time;
			player.position = segment.end_time;
		}
	}

	const now = Date.now();
	if (player.playing && lastTickMs > 0) {
		const elapsed = (now - lastTickMs) / 1000;
		listenedSinceFlush += listenedIncrement(elapsed, player.speed);
	}
	lastTickMs = now;

	if (now - lastFlushedAt > 15_000) {
		saveLastPlayed();
		void flushProgress(false);
	}
}

export async function handleEnded() {
	player.playing = false;
	await flushProgress(true);

	if (player.sleepMode === 'end_of_episode') {
		clearSleepTimer();
		return;
	}
	if (!player.autoPlay) return;
	await playNextInQueue();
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
	const speedSaved = calculateSpeedSaved(listened, player.speed);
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
	} else {
		broadcastSync('progress');
	}
}

function updateMediaSession(episode: Episode) {
	if (typeof navigator === 'undefined' || !('mediaSession' in navigator)) return;
	navigator.mediaSession.metadata = new MediaMetadata({
		title: episode.title,
		artist: episode.podcast_title ?? undefined,
		artwork: episode.image_url ? [{ src: episode.image_url }] : [{ src: '/mion.svg' }]
	});
	navigator.mediaSession.setActionHandler('play', togglePlay);
	navigator.mediaSession.setActionHandler('pause', togglePlay);
	navigator.mediaSession.setActionHandler('seekbackward', () => skipBy(-15));
	navigator.mediaSession.setActionHandler('seekforward', () => skipBy(30));
	navigator.mediaSession.setActionHandler('nexttrack', () => {
		void playNextInQueue();
	});
}
