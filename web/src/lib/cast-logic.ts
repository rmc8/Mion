export interface CastSessionInfo {
	media_url: string;
	content_type: string;
	title: string;
	subtitle?: string | null;
	artwork_url?: string | null;
	position_seconds?: number | null;
	duration_seconds?: number | null;
}

export interface CastMediaPayload {
	contentId: string;
	contentType: string;
	streamType: 'BUFFERED';
	title: string;
	subtitle?: string;
	images: string[];
	startTime: number;
}

export function isCastBrowserSupported(userAgent: string): boolean {
	if (!userAgent || /CriOS\//.test(userAgent)) return false;
	return /\b(Chrome|Chromium|Edg)\//.test(userAgent);
}

export function castMediaKind(contentType: string): 'video' | 'audio' {
	return contentType.trim().toLowerCase().startsWith('video/') ? 'video' : 'audio';
}

export function castMetadataPayload(session: CastSessionInfo): CastMediaPayload {
	return {
		contentId: session.media_url,
		contentType: session.content_type || 'audio/mpeg',
		streamType: 'BUFFERED',
		title: session.title,
		subtitle: session.subtitle ?? undefined,
		images: session.artwork_url ? [session.artwork_url] : [],
		startTime: Math.max(0, session.position_seconds ?? 0)
	};
}
