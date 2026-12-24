import {
	apiRequest,
	type ChapterItem,
	type ChaptersResponse,
	type Episode,
	type SkipSegment,
	type SkipSegmentsResponse
} from '$lib/api/client.svelte';

export interface PlayerMetadataTarget {
	current: Episode | null;
	chapters: ChapterItem[];
	skipSegments: SkipSegment[];
}

export async function fetchChaptersForEpisode(target: PlayerMetadataTarget, episodeId: number): Promise<void> {
	try {
		const res = await apiRequest<ChaptersResponse>(`/api/v1/episodes/${episodeId}/chapters`);
		if (target.current?.id === episodeId) {
			target.chapters = res.chapters;
		}
	} catch {
		if (target.current?.id === episodeId) {
			target.chapters = [];
		}
	}
}

export async function fetchSkipSegmentsForEpisode(target: PlayerMetadataTarget, episodeId: number): Promise<void> {
	try {
		const res = await apiRequest<SkipSegmentsResponse>(`/api/v1/episodes/${episodeId}/skip-segments`);
		if (target.current?.id === episodeId) {
			target.skipSegments = res.segments;
		}
	} catch {
		if (target.current?.id === episodeId) {
			target.skipSegments = [];
		}
	}
}
