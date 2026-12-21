import { describe, expect, it } from 'vitest';
import { isVideoMediaType, isYoutubeMediaType } from './media';

describe('media helpers', () => {
	it('detects video media types', () => {
		expect(isVideoMediaType('video/mp4')).toBe(true);
		expect(isVideoMediaType('VIDEO/WEBM; codecs=vp9')).toBe(true);
		expect(isVideoMediaType('audio/mpeg')).toBe(false);
		expect(isVideoMediaType(null)).toBe(false);
	});

	it('detects YouTube episode media type', () => {
		expect(isYoutubeMediaType('video/youtube')).toBe(true);
		expect(isYoutubeMediaType(' Video/YouTube ')).toBe(true);
		expect(isYoutubeMediaType('video/mp4')).toBe(false);
		expect(isYoutubeMediaType(undefined)).toBe(false);
	});
});
