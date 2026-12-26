import { apiRequest } from './client.svelte';
import type { EpisodeShare } from './types/library';

export function isActiveShare(share: EpisodeShare, nowMs = Date.now()): boolean {
	return share.expires_at === null || share.expires_at * 1000 > nowMs;
}

/** Returns an active share link for the episode, creating one only when none exists. */
export async function ensureActiveShare(episodeId: number): Promise<EpisodeShare> {
	const shares = await apiRequest<EpisodeShare[]>(`/api/v1/episodes/${episodeId}/shares`).catch(
		() => []
	);
	const active = shares.find((share) => isActiveShare(share));
	if (active) return active;
	return apiRequest<EpisodeShare>(`/api/v1/episodes/${episodeId}/shares`, {
		method: 'POST',
		body: JSON.stringify({})
	});
}
