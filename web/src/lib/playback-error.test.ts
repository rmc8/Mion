import { describe, expect, it } from 'vitest';
import { classifyPlaybackError, playbackErrorKey } from './playback-error';

describe('playback-error', () => {
	it('flags HTTP audio on an HTTPS page as mixed content', () => {
		expect(
			classifyPlaybackError({
				url: 'http://media.example.com/ep.mp3',
				pageUrl: 'https://mion.example.com/episodes/1'
			})
		).toBe('mixed_content');
	});

	it('maps media element error codes', () => {
		expect(classifyPlaybackError({ url: 'https://x/a.mp3', pageUrl: 'https://mion', mediaErrorCode: 2 })).toBe(
			'network'
		);
		expect(classifyPlaybackError({ url: 'https://x/a.mp3', pageUrl: 'https://mion', mediaErrorCode: 3 })).toBe(
			'decode'
		);
		expect(classifyPlaybackError({ url: 'https://x/a.mp3', pageUrl: 'https://mion', mediaErrorCode: 4 })).toBe(
			'source_rejected'
		);
	});

	it('maps play() rejection names and unknown failures', () => {
		expect(
			classifyPlaybackError({
				url: 'https://x/a.mp3',
				pageUrl: 'https://mion',
				errorName: 'NotSupportedError'
			})
		).toBe('source_rejected');
		expect(classifyPlaybackError({ url: 'blob:abc', pageUrl: 'https://mion' })).toBe('unknown');
	});

	it('returns a distinct translation key for every kind', () => {
		const keys = new Set(
			(['mixed_content', 'source_rejected', 'network', 'decode', 'unknown'] as const).map(playbackErrorKey)
		);
		expect(keys.size).toBe(5);
	});
});
