import { apiRequest } from '$lib/api/client.svelte';

export interface ExternalPlayerUrl {
	episode_id: number;
	title?: string;
	url: string;
	expires_in_seconds?: number;
}

/** Opens an episode in the system/default external player via a short-lived signed URL. */
export async function openEpisodeInExternalPlayer(episodeId: number): Promise<void> {
	const popup = typeof window !== 'undefined' ? window.open('about:blank', '_blank') : null;
	try {
		const result = await apiRequest<ExternalPlayerUrl>(`/api/v1/episodes/${episodeId}/external-url`, {
			method: 'POST'
		});
		if (popup) {
			popup.opener = null;
			popup.location.href = result.url;
		} else if (typeof window !== 'undefined') {
			window.location.href = result.url;
		}
	} catch (error) {
		popup?.close();
		throw error;
	}
}
