import { apiRequest, authStore, type EpisodeBookmark } from '$lib/api/client.svelte';

export const playerBookmarks = $state<{
	episodeId: number;
	items: EpisodeBookmark[];
	loading: boolean;
	loaded: boolean;
}>({
	episodeId: 0,
	items: [],
	loading: false,
	loaded: false
});

let requestToken = 0;

export async function loadPlayerBookmarks(episodeId: number, force = false): Promise<void> {
	if (!episodeId || !authStore.token) {
		requestToken += 1;
		playerBookmarks.episodeId = episodeId;
		playerBookmarks.items = [];
		playerBookmarks.loading = false;
		playerBookmarks.loaded = false;
		return;
	}
	if (!force && playerBookmarks.episodeId === episodeId && playerBookmarks.loaded) {
		return;
	}
	const token = ++requestToken;
	playerBookmarks.episodeId = episodeId;
	playerBookmarks.loading = true;
	try {
		const items = await apiRequest<EpisodeBookmark[]>(`/api/v1/episodes/${episodeId}/bookmarks`);
		if (token !== requestToken) return;
		playerBookmarks.items = items;
		playerBookmarks.loaded = true;
	} catch {
		if (token !== requestToken) return;
		playerBookmarks.items = [];
		playerBookmarks.loaded = false;
	} finally {
		if (token === requestToken) playerBookmarks.loading = false;
	}
}

export async function deletePlayerBookmark(bookmark: EpisodeBookmark): Promise<boolean> {
	try {
		await apiRequest(`/api/v1/episodes/${bookmark.episode_id}/bookmarks/${bookmark.id}`, {
			method: 'DELETE'
		});
		if (playerBookmarks.episodeId === bookmark.episode_id) {
			playerBookmarks.items = playerBookmarks.items.filter((item) => item.id !== bookmark.id);
		}
		return true;
	} catch {
		return false;
	}
}
