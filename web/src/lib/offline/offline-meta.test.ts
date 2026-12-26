import { describe, expect, it } from 'vitest';
import {
	addOfflineMeta,
	OFFLINE_META_KEY,
	offlineAudioCacheKey,
	parseOfflineMeta,
	removeOfflineMeta,
	type OfflineEpisodeMeta
} from './offline-meta';

describe('offline metadata', () => {
	it('uses a stable storage and cache key format', () => {
		expect(OFFLINE_META_KEY).toBe('mion-offline-episodes');
		expect(offlineAudioCacheKey(42)).toBe('/__offline_audio__/episode/42');
	});

	it('parses valid entries and drops malformed ones', () => {
		const meta = parseOfflineMeta(
			JSON.stringify({
				'1': { id: 1, bytes: 1200, savedAt: 100 },
				'2': { id: 2, bytes: 'bad', savedAt: 100 },
				'3': { id: 3, bytes: -1, savedAt: 100 },
				bad: { id: 4, bytes: 1, savedAt: 100 }
			})
		);
		expect(meta).toEqual({ 1: { id: 1, bytes: 1200, savedAt: 100 } });
	});

	it('returns an empty map for invalid JSON or non-object data', () => {
		expect(parseOfflineMeta(null)).toEqual({});
		expect(parseOfflineMeta('broken')).toEqual({});
		expect(parseOfflineMeta('[]')).toEqual({});
	});

	it('adds and removes episodes without mutating the previous map', () => {
		const initial: Record<number, OfflineEpisodeMeta> = {};
		const added = addOfflineMeta(initial, 7, 2048, 99);
		expect(initial).toEqual({});
		expect(added).toEqual({ 7: { id: 7, bytes: 2048, savedAt: 99 } });

		const removed = removeOfflineMeta(added, 7);
		expect(removed).toEqual({});
		expect(added[7]).toEqual({ id: 7, bytes: 2048, savedAt: 99 });
		expect(removeOfflineMeta(removed, 99)).toBe(removed);
	});

	it('clamps negative byte counts', () => {
		expect(addOfflineMeta({}, 1, -10, 5)[1]?.bytes).toBe(0);
	});
});
