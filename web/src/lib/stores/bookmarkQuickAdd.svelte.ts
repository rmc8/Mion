export const bookmarkQuickAdd = $state<{ pending: boolean }>({ pending: false });

export function requestQuickBookmark(): void {
	bookmarkQuickAdd.pending = true;
}

export function consumeQuickBookmark(): void {
	bookmarkQuickAdd.pending = false;
}
