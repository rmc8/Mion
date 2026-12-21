import { authStore, usesApiKeyHeader, type Episode } from '$lib/api/client.svelte';
import { withBase } from '$lib/api/base';
import {
	addOfflineMeta,
	offlineAudioCacheKey,
	parseOfflineMeta,
	removeOfflineMeta,
	OFFLINE_META_KEY,
	type OfflineEpisodeMeta
} from './offline-meta';

export type { OfflineEpisodeMeta };

const AUDIO_CACHE_NAME = 'mion-audio-v1';

function loadInitialMeta(): Record<number, OfflineEpisodeMeta> {
	if (typeof window === 'undefined') return {};
	try {
		return parseOfflineMeta(localStorage.getItem(OFFLINE_META_KEY));
	} catch {
		return {};
	}
}

function persistMeta(meta: Record<number, OfflineEpisodeMeta>) {
	if (typeof window === 'undefined') return;
	try {
		localStorage.setItem(OFFLINE_META_KEY, JSON.stringify(meta));
	} catch {
		// ignore quota errors
	}
}

export const offlineStore = $state<{
	items: Record<number, OfflineEpisodeMeta>;
	busyIds: Record<number, boolean>;
}>({
	items: loadInitialMeta(),
	busyIds: {}
});

export function isEpisodeOffline(episodeId: number): boolean {
	return Boolean(offlineStore.items[episodeId]);
}

export function isEpisodeOfflineBusy(episodeId: number): boolean {
	return Boolean(offlineStore.busyIds[episodeId]);
}

function cacheKeyFor(episodeId: number): string {
	return offlineAudioCacheKey(episodeId);
}

export function canUseOfflineStorage(): boolean {
	return typeof window !== 'undefined' && 'caches' in window && window.isSecureContext;
}

export async function downloadEpisodeOffline(episode: Episode): Promise<boolean> {
	if (!canUseOfflineStorage()) return false;
	offlineStore.busyIds[episode.id] = true;
	try {
		// Prefer Mion's authenticated media proxy (handles CORS & server-side cache).
		const headers = new Headers();
		if (usesApiKeyHeader(authStore.token)) {
			headers.set('X-API-Key', authStore.token);
		}
		const sourceUrl = withBase(`/media/episodes/${episode.id}`);
		const response = await fetch(sourceUrl, { headers });
		if (!response.ok) return false;

		const blob = await response.blob();
		const cache = await caches.open(AUDIO_CACHE_NAME);
		const stored = new Response(blob, {
			headers: {
				'Content-Type': blob.type || episode.media_type || 'audio/mpeg',
				'Content-Length': String(blob.size)
			}
		});
		await cache.put(cacheKeyFor(episode.id), stored);

		offlineStore.items = addOfflineMeta(offlineStore.items, episode.id, blob.size, Date.now());
		persistMeta(offlineStore.items);
		return true;
	} catch {
		return false;
	} finally {
		offlineStore.busyIds[episode.id] = false;
	}
}

export async function removeOfflineEpisode(episodeId: number): Promise<void> {
	if (!canUseOfflineStorage()) return;
	offlineStore.busyIds[episodeId] = true;
	try {
		const cache = await caches.open(AUDIO_CACHE_NAME);
		await cache.delete(cacheKeyFor(episodeId));
		offlineStore.items = removeOfflineMeta(offlineStore.items, episodeId);
		persistMeta(offlineStore.items);
	} finally {
		offlineStore.busyIds[episodeId] = false;
	}
}

export async function getOfflineAudioUrl(episodeId: number): Promise<string | null> {
	if (!canUseOfflineStorage() || !isEpisodeOffline(episodeId)) return null;
	try {
		const cache = await caches.open(AUDIO_CACHE_NAME);
		const match = await cache.match(cacheKeyFor(episodeId));
		if (!match) return null;
		const blob = await match.blob();
		return URL.createObjectURL(blob);
	} catch {
		return null;
	}
}
