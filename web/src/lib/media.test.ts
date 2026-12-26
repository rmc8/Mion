import { describe, expect, it } from 'vitest';
import { isVideoMediaType, isYtdlpMediaType } from './media';

describe('media helpers', () => {
	it('detects video media types', () => {
		expect(isVideoMediaType('video/mp4')).toBe(true);
		expect(isVideoMediaType('VIDEO/WEBM; codecs=vp9')).toBe(true);
		expect(isVideoMediaType('audio/mpeg')).toBe(false);
		expect(isVideoMediaType(null)).toBe(false);
	});

	it('detects yt-dlp episode media types', () => {
		expect(isYtdlpMediaType('video/youtube')).toBe(true);
		expect(isYtdlpMediaType('video/ytdlp')).toBe(true);
		expect(isYtdlpMediaType(' Video/YouTube ')).toBe(true);
		expect(isYtdlpMediaType('video/mp4')).toBe(false);
		expect(isYtdlpMediaType(undefined)).toBe(false);
	});
});
