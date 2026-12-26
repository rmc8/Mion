import { describe, expect, it } from 'vitest';
import { averageColor } from './coverColor';

function pixels(entries: [number, number, number, number?][]) {
	return new Uint8ClampedArray(entries.flatMap(([r, g, b, a = 255]) => [r, g, b, a]));
}

describe('cover color extraction', () => {
	it('returns null when there are no opaque pixels', () => {
		expect(averageColor(pixels([[10, 20, 30, 0], [255, 255, 255, 10]]))).toBeNull();
		expect(averageColor(new Uint8ClampedArray())).toBeNull();
	});

	it('averages opaque pixels and ignores transparent ones', () => {
		expect(averageColor(pixels([[255, 0, 0], [0, 0, 255], [0, 0, 0, 0]]))).toBe('128 0 128');
	});

	it('weights saturated colors more than gray pixels', () => {
		const result = averageColor(pixels([[255, 0, 0], [100, 100, 100]]));
		expect(result).not.toBeNull();
		const [r, g, b] = result!.split(' ').map(Number);
		expect(r).toBeGreaterThan(180);
		expect(g).toBeLessThan(60);
		expect(b).toBeLessThan(60);
	});
});
