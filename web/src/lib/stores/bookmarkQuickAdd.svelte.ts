export const bookmarkQuickAdd = $state<{ pending: boolean }>({ pending: false });

export function requestQuickBookmark() {
	bookmarkQuickAdd.pending = true;
}

export function consumeQuickBookmark() {
	bookmarkQuickAdd.pending = false;
}
