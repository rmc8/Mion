import { describe, expect, it } from 'vitest';
import { tokenizeShowNotes } from './show-notes';

describe('tokenizeShowNotes', () => {
	it('returns a single text segment when there are no tokens', () => {
		expect(tokenizeShowNotes('Just show notes')).toEqual([{ kind: 'text', value: 'Just show notes' }]);
	});

	it('returns an empty array for empty text', () => {
		expect(tokenizeShowNotes('')).toEqual([]);
	});

	it('parses m:ss and h:mm:ss timestamps', () => {
		expect(tokenizeShowNotes('Intro 1:05 then 1:02:03')).toEqual([
			{ kind: 'text', value: 'Intro ' },
			{ kind: 'timestamp', value: '1:05', seconds: 65 },
			{ kind: 'text', value: ' then ' },
			{ kind: 'timestamp', value: '1:02:03', seconds: 3723 }
		]);
	});

	it('keeps out-of-range timestamps as text', () => {
		expect(tokenizeShowNotes('bad 1:99')).toEqual([{ kind: 'text', value: 'bad 1:99' }]);
	});

	it('extracts URLs and trims trailing punctuation', () => {
		expect(tokenizeShowNotes('See https://example.com/episode.')).toEqual([
			{ kind: 'text', value: 'See ' },
			{ kind: 'url', value: 'https://example.com/episode' },
			{ kind: 'text', value: '.' }
		]);
	});

	it('does not treat a timestamp inside a URL as a timestamp', () => {
		const result = tokenizeShowNotes('https://example.com/a/1:05');
		expect(result.some((s) => s.kind === 'timestamp')).toBe(false);
		expect(result.some((s) => s.kind === 'url')).toBe(true);
	});

	it('preserves all original text across segments', () => {
		const input = 'Listen at 0:30: https://example.com/notes, then 12:34.';
		const joined = tokenizeShowNotes(input)
			.map((s) => s.value)
			.join('');
		expect(joined).toBe(input);
	});
});
