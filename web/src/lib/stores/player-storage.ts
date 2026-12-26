import type { Episode } from '$lib/api/client.svelte';
import { DEFAULT_PLAYER_PREFS, parsePlayerPrefs, type PlayerPrefs } from './player-logic';

const PREFS_KEY = 'mion-player-prefs';
const LAST_PLAYED_KEY = 'mion-last-played';

export interface LastPlayedSnapshot {
	episode: Episode;
	position: number;
	duration: number;
}

export function loadLastPlayed(): LastPlayedSnapshot | null {
	if (typeof window === 'undefined') return null;
	try {
		const raw = localStorage.getItem(LAST_PLAYED_KEY);
		if (!raw) return null;
		const parsed = JSON.parse(raw) as Partial<LastPlayedSnapshot>;
		if (!parsed.episode || typeof parsed.episode.id !== 'number') return null;
		return {
			episode: parsed.episode,
			position: typeof parsed.position === 'number' && parsed.position >= 0 ? parsed.position : 0,
			duration:
				typeof parsed.duration === 'number' && parsed.duration > 0
					? parsed.duration
					: (parsed.episode.duration_seconds ?? 0)
		};
	} catch {
		return null;
	}
}

export function saveLastPlayed(snapshot: LastPlayedSnapshot): void {
	if (typeof window === 'undefined') return;
	try {
		localStorage.setItem(LAST_PLAYED_KEY, JSON.stringify(snapshot));
	} catch {
		// ignore storage errors
	}
}

export function loadPrefs(): PlayerPrefs {
	if (typeof window === 'undefined') return { ...DEFAULT_PLAYER_PREFS };
	try {
		return parsePlayerPrefs(localStorage.getItem(PREFS_KEY));
	} catch {
		return { ...DEFAULT_PLAYER_PREFS };
	}
}

export function savePrefs(prefs: PlayerPrefs): void {
	if (typeof window === 'undefined') return;
	try {
		localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
	} catch {
		// ignore storage errors
	}
}
