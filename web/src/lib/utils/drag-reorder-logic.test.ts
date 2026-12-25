import { describe, expect, it } from 'vitest';
import { dropGapForPointer, moveToGap, targetIndexForGap } from './drag-reorder-logic';

describe('dropGapForPointer', () => {
	it('selects the gap before a row in its upper half', () => {
		expect(dropGapForPointer(109, 100, 40, 2)).toBe(2);
	});

	it('selects the gap after a row in its lower half', () => {
		expect(dropGapForPointer(121, 100, 40, 2)).toBe(3);
	});

	it('uses the midpoint boundary consistently', () => {
		expect(dropGapForPointer(119, 100, 40, 2)).toBe(2);
		expect(dropGapForPointer(120, 100, 40, 2)).toBe(3);
	});
});

describe('targetIndexForGap', () => {
	it('returns null for no-op gaps around the source item', () => {
		expect(targetIndexForGap(1, 0)).toBe(0);
		expect(targetIndexForGap(1, 1)).toBeNull();
		expect(targetIndexForGap(1, 2)).toBeNull();
		expect(targetIndexForGap(1, 3)).toBe(2);
	});

	it('returns null for invalid input', () => {
		expect(targetIndexForGap(-1, 2)).toBeNull();
		expect(targetIndexForGap(0, -1)).toBeNull();
	});
});

describe('moveToGap', () => {
	const items = ['A', 'B', 'C', 'D'];

	it('moves down across later items', () => {
		expect(moveToGap(items, 0, 3)).toEqual(['B', 'C', 'A', 'D']);
	});

	it('moves up across earlier items', () => {
		expect(moveToGap(items, 3, 1)).toEqual(['A', 'D', 'B', 'C']);
	});

	it('moves to the end and to the front', () => {
		expect(moveToGap(items, 1, 4)).toEqual(['A', 'C', 'D', 'B']);
		expect(moveToGap(items, 2, 0)).toEqual(['C', 'A', 'B', 'D']);
	});

	it('keeps the original order for no-op moves and invalid sources', () => {
		expect(moveToGap(items, 1, 1)).toEqual(items);
		expect(moveToGap(items, 1, 2)).toEqual(items);
		expect(moveToGap(items, 9, 2)).toEqual(items);
	});
});
