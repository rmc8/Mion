import { apiRequest, type ChapterItem, type Episode, type QueueResponse, type SkipSegment } from '$lib/api/client.svelte';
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
	AUDIO_QUALITIES,
	PLAYBACK_SPEEDS,
	calculateSpeedSaved,
	listenedIncrement,
	normalizeSpeed,
	resolvePlaybackSpeed,
	normalizeVolume,
	resumePosition,
	stepSpeedValue,
	type AudioQuality
} from './player-logic';
import { createSleepTimer, type SleepTimerMode } from './player-sleep';
import { fetchChaptersForEpisode, fetchSkipSegmentsForEpisode } from './player-metadata';
import { updateMediaSession } from './player-media-session';
import { clearPlaybackError, playbackError, reportPlaybackError } from './playback-error.svelte';
import { loadLastPlayed, loadPrefs, saveLastPlayed as persistLastPlayed, savePrefs as persistPrefs } from './player-storage';
import {
	applyVoiceBoostGraph,
	attachVoiceBoostAudio,
	sampleRms,
	toggleVoiceBoostState
} from './player-voice-boost';

export { PLAYBACK_SPEEDS };

function saveLastPlayed() {
	if (!player.current) return;
	persistLastPlayed({
		episode: player.current,
		position: player.position,
		duration: player.duration
	});
}

function savePrefs() {
	persistPrefs({
		speed: defaultSpeed,
		volume: player.volume,
		muted: player.muted,
		autoPlay: player.autoPlay,
		showRemaining: player.showRemaining,
		voiceBoost: player.voiceBoost,
		skipAds: player.skipAds,
		trimSilence: player.trimSilence,
		skipBackSeconds: player.skipBackSeconds,
		skipForwardSeconds: player.skipForwardSeconds,
		autoCompleteRemainingSeconds: player.autoCompleteRemainingSeconds,
		defaultSkipIntroSeconds: player.defaultSkipIntroSeconds,
		defaultSkipOutroSeconds: player.defaultSkipOutroSeconds,
		audioQuality: player.audioQuality
	});
}

const TRIM_THRESHOLD = 0.008;
const TRIM_SILENCE_MS = 500;
const TRIM_BOOST_FACTOR = 4;
let trimTimer: number | null = null;
let silentMs = 0;
let trimBoosting = false;

function restorePlaybackRate() {
	if (audioEl && trimBoosting) {
		audioEl.playbackRate = player.speed;
	}
	trimBoosting = false;
	silentMs = 0;
}

function trimTick() {
	if (!player.trimSilence || !audioEl || audioEl.paused) {
		restorePlaybackRate();
		return;
	}
	const rms = sampleRms();
	if (rms === null) {
		restorePlaybackRate();
		return;
	}
	if (rms < TRIM_THRESHOLD) {
		silentMs += 50;
		if (silentMs >= TRIM_SILENCE_MS && !trimBoosting) {
			trimBoosting = true;
			audioEl.playbackRate = Math.min(Math.max(player.speed * TRIM_BOOST_FACTOR, 2), 4);
		}
	} else if (trimBoosting) {
		restorePlaybackRate();
	} else {
		silentMs = 0;
	}
}

function ensureTrimLoop() {
	if (trimTimer !== null || typeof window === 'undefined') return;
	trimTimer = window.setInterval(trimTick, 50);
}

function stopTrimLoop() {
	if (trimTimer !== null) {
		window.clearInterval(trimTimer);
		trimTimer = null;
	}
	restorePlaybackRate();
}

export function toggleTrimSilence() {
	player.trimSilence = !player.trimSilence;
	if (player.trimSilence) {
		if (audioEl && audioEl.src) applyVoiceBoostGraph(player.voiceBoost, true);
		ensureTrimLoop();
	} else {
		stopTrimLoop();
	}
	savePrefs();
}

export function setAudioQuality(quality: AudioQuality) {
	if (!AUDIO_QUALITIES.includes(quality)) return;
	player.audioQuality = quality;
	savePrefs();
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

export type { SleepTimerMode } from './player-sleep';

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
	trimSilence: boolean;
	skipBackSeconds: number;
	skipForwardSeconds: number;
	autoCompleteRemainingSeconds: number;
	defaultSkipIntroSeconds: number;
	defaultSkipOutroSeconds: number;
	audioQuality: AudioQuality;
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
	trimSilence: initialPrefs.trimSilence,
	skipBackSeconds: initialPrefs.skipBackSeconds,
	skipForwardSeconds: initialPrefs.skipForwardSeconds,
	autoCompleteRemainingSeconds: initialPrefs.autoCompleteRemainingSeconds,
	defaultSkipIntroSeconds: initialPrefs.defaultSkipIntroSeconds,
	defaultSkipOutroSeconds: initialPrefs.defaultSkipOutroSeconds,
	audioQuality: initialPrefs.audioQuality,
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
let activeBlobUrl: string | null = null;
let lastFlushedAt = 0;
let listenedSinceFlush = 0;
let lastTickMs = 0;

const sleepTimer = createSleepTimer(player, () => {
	if (audioEl && !audioEl.paused) {
		audioEl.pause();
		void flushProgress(false);
	}
});

function revokeActiveBlobUrl() {
	if (activeBlobUrl) {
		URL.revokeObjectURL(activeBlobUrl);
		activeBlobUrl = null;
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
	attachVoiceBoostAudio(element);
	if (player.trimSilence) ensureTrimLoop();
	audioEl.playbackRate = player.speed;
	audioEl.volume = player.volume;
	audioEl.muted = player.muted;
	audioEl.addEventListener('error', () => {
		const code = audioEl?.error?.code;
		if (code === 1) return;
		const url = audioEl?.currentSrc || audioEl?.src || player.current?.audio_url || '';
		failPlayback(url, code, null);
	});
}

function failPlayback(
	url: string,
	mediaErrorCode: number | null | undefined,
	errorName: string | null
): void {
	if (!player.current) return;
	player.playing = false;
	reportPlaybackError(player.current, player.position, url, mediaErrorCode, errorName);
}

function playRejectionName(error: unknown): string | null {
	if (error instanceof DOMException) return error.name;
	if (error instanceof Error) return error.name;
	return null;
}

export function retryPlayback(): void {
	const error = playbackError.current;
	if (!error) return;
	clearPlaybackError();
	playEpisode(error.episode, error.position);
}

export function toggleVoiceBoost(): boolean {
	const next = toggleVoiceBoostState(player.voiceBoost);
	if (next === null) return false;
	player.voiceBoost = next;
	savePrefs();
	return true;
}

export function playEpisode(episode: Episode, startAt?: number) {
	clearPlaybackError();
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

	void fetchChaptersForEpisode(player, episode.id);
	if (player.skipAds) {
		void fetchSkipSegmentsForEpisode(player, episode.id);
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
		const qualityQuery =
			player.audioQuality !== 'original'
				? `?quality=${encodeURIComponent(player.audioQuality)}`
				: '';
		const remoteUrl = `${withBase(`/media/episodes/${episode.id}`)}${qualityQuery}`;
		const sourceUrl = localUrl ?? remoteUrl;
		if (
			!localUrl &&
			remoteUrl.startsWith('http://') &&
			typeof window !== 'undefined' &&
			window.location.protocol === 'https:'
		) {
			audioEl.pause();
			audioEl.removeAttribute('src');
			failPlayback(remoteUrl, null, null);
			return;
		}
		audioEl.src = sourceUrl;
		if (resumeAt > 0) {
			audioEl.currentTime = resumeAt;
		}
		audioEl.playbackRate = player.speed;
		audioEl.volume = player.volume;
		audioEl.muted = player.muted;
		if (player.voiceBoost || player.trimSilence) {
			applyVoiceBoostGraph(player.voiceBoost, player.trimSilence);
		}
		saveLastPlayed();
		try {
			await audioEl.play();
		} catch (error) {
			player.playing = false;
			const name = playRejectionName(error);
			if (name !== 'AbortError' && name !== 'NotAllowedError') {
				failPlayback(sourceUrl, audioEl?.error?.code ?? null, name);
			}
		}
	})();
	updateMediaSession(episode, { togglePlay, skipBy, playNextInQueue });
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
		void audioEl.play().catch((error) => {
			const name = playRejectionName(error);
			if (name !== 'AbortError' && name !== 'NotAllowedError') {
				failPlayback(audioEl?.currentSrc || audioEl?.src || '', audioEl?.error?.code, name);
			}
		});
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
			void audioEl.play().catch((error) => {
				player.playing = false;
				const name = playRejectionName(error);
				if (name !== 'AbortError' && name !== 'NotAllowedError') {
					failPlayback(audioEl?.currentSrc || audioEl?.src || '', audioEl?.error?.code, name);
				}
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
	trimBoosting = false;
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
		void fetchSkipSegmentsForEpisode(player, player.current.id);
	}
	savePrefs();
}

export function setSleepTimerMinutes(minutes: number) {
	sleepTimer.setMinutes(minutes);
}

export function setSleepEndOfEpisode() {
	sleepTimer.setEndOfEpisode();
}

export function clearSleepTimer() {
	sleepTimer.clear();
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

