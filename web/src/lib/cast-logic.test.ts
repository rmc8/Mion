import { describe, expect, it } from 'vitest';
import { castMediaKind, castMetadataPayload, isCastBrowserSupported } from './cast-logic';

describe('cast-logic', () => {
	it('detects Chromium browsers that support the Cast sender SDK', () => {
		expect(isCastBrowserSupported('Mozilla/5.0 (Macintosh) AppleWebKit/537.36 Chrome/130.0.0.0 Safari/537.36')).toBe(true);
		expect(isCastBrowserSupported('Mozilla/5.0 Edg/130.0.0.0')).toBe(true);
		expect(isCastBrowserSupported('Mozilla/5.0 (iPhone) CriOS/130.0.0.0 Mobile')).toBe(false);
		expect(isCastBrowserSupported('Mozilla/5.0 (Macintosh) Safari/605.1.15')).toBe(false);
		expect(isCastBrowserSupported('')).toBe(false);
	});

	it('detects media kind from content type', () => {
		expect(castMediaKind('video/mp4')).toBe('video');
		expect(castMediaKind('audio/mpeg')).toBe('audio');
		expect(castMediaKind('')).toBe('audio');
	});

	it('builds a LoadRequest payload from a cast session', () => {
		const payload = castMetadataPayload({
			media_url: 'https://mion.example/api/v1/cast/media/7?token=abc',
			content_type: 'audio/mpeg',
			title: 'Episode',
			subtitle: 'Show',
			artwork_url: 'https://mion.example/art.jpg',
			position_seconds: 12.5
		});
		expect(payload).toEqual({
			contentId: 'https://mion.example/api/v1/cast/media/7?token=abc',
			contentType: 'audio/mpeg',
			streamType: 'BUFFERED',
			title: 'Episode',
			subtitle: 'Show',
			images: ['https://mion.example/art.jpg'],
			startTime: 12.5
		});
		expect(castMetadataPayload({ media_url: 'u', content_type: 'audio/mpeg', title: 'T', position_seconds: -5 }).startTime).toBe(0);
	});
});
