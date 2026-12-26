/** Returns the insertion gap (0..length) for a pointer over row `index`. */
export function dropGapForPointer(clientY: number, top: number, height: number, index: number): number {
	return clientY < top + height / 2 ? index : index + 1;
}

/** Converts a source index and insertion gap to the final index, or null for a no-op move. */
export function targetIndexForGap(from: number, gap: number): number | null {
	if (from < 0 || gap < 0) return null;
	const target = gap > from ? gap - 1 : gap;
	return target === from ? null : target;
}

/** Moves an item to an insertion gap (0..items.length) in the original list. */
export function moveToGap<T>(items: readonly T[], from: number, gap: number): T[] {
	if (from < 0 || from >= items.length) return [...items];
	const target = targetIndexForGap(from, Math.min(gap, items.length));
	if (target === null) return [...items];
	const next = [...items];
	const [moved] = next.splice(from, 1);
	if (moved === undefined) return [...items];
	next.splice(target, 0, moved);
	return next;
}
