export const PLAYBACK_SPEEDS = [0.75, 1, 1.2, 1.25, 1.5, 1.75, 2, 2.5, 3];

export const AUDIO_QUALITIES = ['original', 'smooth', 'standard', 'high'] as const;
export type AudioQuality = (typeof AUDIO_QUALITIES)[number];

export interface PlayerPrefs {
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
}

export const DEFAULT_PLAYER_PREFS: PlayerPrefs = {
	speed: 1.0,
	volume: 1.0,
	muted: false,
	autoPlay: true,
	showRemaining: false,
	voiceBoost: false,
	skipAds: false,
	trimSilence: false,
	skipBackSeconds: 15,
	skipForwardSeconds: 30,
	autoCompleteRemainingSeconds: 30,
	defaultSkipIntroSeconds: 0,
	defaultSkipOutroSeconds: 0,
	audioQuality: 'original'
};

function clamp(value: number, min: number, max: number): number {
	return Math.max(min, Math.min(max, value));
}

export function normalizeSpeed(rate: number): number {
	return clamp(Math.round(rate * 100) / 100, 0.5, 3.0);
}

/** Uses a podcast-specific speed when set; the 1.0 default defers to the app-wide speed. */
export function resolvePlaybackSpeed(
	podcastSpeed: number | null | undefined,
	defaultSpeed: number
): number {
	if (
		typeof podcastSpeed === 'number' &&
		Number.isFinite(podcastSpeed) &&
		Math.abs(podcastSpeed - 1) > 0.001
	) {
		return normalizeSpeed(podcastSpeed);
	}
	return normalizeSpeed(defaultSpeed);
}

export function stepSpeedValue(current: number, direction: -1 | 1): number {
	if (direction > 0) {
		const next = PLAYBACK_SPEEDS.find((rate) => rate > current + 0.001);
		return next ?? PLAYBACK_SPEEDS[PLAYBACK_SPEEDS.length - 1] ?? current;
	}
	return PLAYBACK_SPEEDS.findLast((rate) => rate < current - 0.001) ?? PLAYBACK_SPEEDS[0] ?? current;
}

export function normalizeVolume(value: number): number {
	return clamp(value, 0, 1);
}

export function parsePlayerPrefs(raw: string | null): PlayerPrefs {
	const defaults = { ...DEFAULT_PLAYER_PREFS };
	if (!raw) return defaults;
	try {
		const parsed = JSON.parse(raw) as Partial<PlayerPrefs>;
		if (!parsed || typeof parsed !== 'object') return defaults;
		return {
			speed: typeof parsed.speed === 'number' ? normalizeSpeed(parsed.speed) : defaults.speed,
			volume: typeof parsed.volume === 'number' ? normalizeVolume(parsed.volume) : defaults.volume,
			muted: Boolean(parsed.muted),
			autoPlay: typeof parsed.autoPlay === 'boolean' ? parsed.autoPlay : defaults.autoPlay,
			showRemaining: Boolean(parsed.showRemaining),
			voiceBoost: Boolean(parsed.voiceBoost),
			skipAds: Boolean(parsed.skipAds),
			trimSilence: Boolean(parsed.trimSilence),
			skipBackSeconds:
				typeof parsed.skipBackSeconds === 'number'
					? clamp(parsed.skipBackSeconds, 5, 120)
					: defaults.skipBackSeconds,
			skipForwardSeconds:
				typeof parsed.skipForwardSeconds === 'number'
					? clamp(parsed.skipForwardSeconds, 5, 120)
					: defaults.skipForwardSeconds,
			autoCompleteRemainingSeconds:
				typeof parsed.autoCompleteRemainingSeconds === 'number'
					? clamp(parsed.autoCompleteRemainingSeconds, 0, 300)
					: defaults.autoCompleteRemainingSeconds,
			defaultSkipIntroSeconds:
				typeof parsed.defaultSkipIntroSeconds === 'number'
					? clamp(parsed.defaultSkipIntroSeconds, 0, 600)
					: defaults.defaultSkipIntroSeconds,
			defaultSkipOutroSeconds:
				typeof parsed.defaultSkipOutroSeconds === 'number'
					? clamp(parsed.defaultSkipOutroSeconds, 0, 600)
					: defaults.defaultSkipOutroSeconds,
			audioQuality: AUDIO_QUALITIES.includes(parsed.audioQuality as AudioQuality)
				? (parsed.audioQuality as AudioQuality)
				: defaults.audioQuality
		};
	} catch {
		return defaults;
	}
}

export function listenedIncrement(elapsedSeconds: number, speed: number): number {
	if (elapsedSeconds <= 0 || elapsedSeconds >= 5) return 0;
	return elapsedSeconds * speed;
}

export function calculateSpeedSaved(listenedSeconds: number, speed: number): number {
	return speed > 1 ? listenedSeconds * (1 - 1 / speed) : 0;
}

export function sleepRemainingSeconds(endsAtMs: number, nowMs: number): number {
	return Math.max(0, Math.ceil((endsAtMs - nowMs) / 1000));
}

export function resumePosition(
	episode: { completed?: boolean; position_seconds?: number | null },
	startAt?: number
): number {
	if (startAt !== undefined) return Math.max(0, startAt);
	if (episode.completed) return 0;
	return Math.max(0, episode.position_seconds ?? 0);
}

export const TRIM_THRESHOLD = 0.008;
export const TRIM_SILENCE_MS = 500;
export const TRIM_BOOST_FACTOR = 4;

export interface TrimSilenceState {
	silentMs: number;
	boosting: boolean;
	playbackRate: number | null;
}

/** Advances the trim-silence state machine for one sampling tick. */
export function evaluateTrimSilence(
	rms: number | null,
	silentMs: number,
	boosting: boolean,
	speed: number,
	tickMs = 50
): TrimSilenceState {
	if (rms === null) {
		return { silentMs: 0, boosting: false, playbackRate: boosting ? speed : null };
	}
	if (rms < TRIM_THRESHOLD) {
		const nextSilentMs = silentMs + tickMs;
		if (nextSilentMs >= TRIM_SILENCE_MS && !boosting) {
			return {
				silentMs: nextSilentMs,
				boosting: true,
				playbackRate: Math.min(Math.max(speed * TRIM_BOOST_FACTOR, 2), 4)
			};
		}
		return { silentMs: nextSilentMs, boosting, playbackRate: null };
	}
	if (boosting) {
		return { silentMs: 0, boosting: false, playbackRate: speed };
	}
	return { silentMs: 0, boosting: false, playbackRate: null };
}
