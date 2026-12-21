export interface OfflineEpisodeMeta {
	id: number;
	bytes: number;
	savedAt: number;
}

export const OFFLINE_META_KEY = 'mion-offline-episodes';

export function offlineAudioCacheKey(episodeId: number): string {
	return `/__offline_audio__/episode/${episodeId}`;
}

export function parseOfflineMeta(raw: string | null): Record<number, OfflineEpisodeMeta> {
	if (!raw) return {};
	try {
		const parsed = JSON.parse(raw) as Record<string, Partial<OfflineEpisodeMeta>>;
		if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) return {};
		const result: Record<number, OfflineEpisodeMeta> = {};
		for (const [key, value] of Object.entries(parsed)) {
			const id = Number(key);
			if (
				Number.isInteger(id) &&
				id > 0 &&
				value &&
				typeof value.bytes === 'number' &&
				value.bytes >= 0 &&
				typeof value.savedAt === 'number' &&
				Number.isFinite(value.savedAt)
			) {
				result[id] = { id, bytes: value.bytes, savedAt: value.savedAt };
			}
		}
		return result;
	} catch {
		return {};
	}
}

export function addOfflineMeta(
	meta: Record<number, OfflineEpisodeMeta>,
	episodeId: number,
	bytes: number,
	savedAt: number
): Record<number, OfflineEpisodeMeta> {
	return {
		...meta,
		[episodeId]: {
			id: episodeId,
			bytes: Math.max(0, bytes),
			savedAt
		}
	};
}

export function removeOfflineMeta(
	meta: Record<number, OfflineEpisodeMeta>,
	episodeId: number
): Record<number, OfflineEpisodeMeta> {
	if (!(episodeId in meta)) return meta;
	const next = { ...meta };
	delete next[episodeId];
	return next;
}
