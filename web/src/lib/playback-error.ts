export type PlaybackErrorKind =
	| 'mixed_content'
	| 'source_rejected'
	| 'network'
	| 'decode'
	| 'unknown';

export interface PlaybackErrorInput {
	url: string;
	pageUrl: string;
	mediaErrorCode?: number | null;
	errorName?: string | null;
}

/**
 * Classifies an <audio> playback failure into a user-facing cause.
 *
 * Browsers do not expose HTTP status or redirect details for media errors, so a
 * source-not-supported / cross-origin failure is reported as "source_rejected"
 * (redirect, Referer, CORS, or HTTPS restriction) rather than pretending to know
 * the exact upstream response.
 */
export function classifyPlaybackError(input: PlaybackErrorInput): PlaybackErrorKind {
	const url = input.url.trim();
	const pageUrl = input.pageUrl.trim();
	if (url.startsWith('http://') && pageUrl.startsWith('https://')) {
		return 'mixed_content';
	}
	if (input.mediaErrorCode === 2) return 'network';
	if (input.mediaErrorCode === 3) return 'decode';
	if (input.mediaErrorCode === 4 || input.errorName === 'NotSupportedError') {
		return 'source_rejected';
	}
	return 'unknown';
}

export type PlaybackErrorMessageKey =
	| 'playbackErrorMixedContent'
	| 'playbackErrorSourceRejected'
	| 'playbackErrorNetwork'
	| 'playbackErrorDecode'
	| 'playbackErrorUnknown';

export function playbackErrorKey(kind: PlaybackErrorKind): PlaybackErrorMessageKey {
	switch (kind) {
		case 'mixed_content':
			return 'playbackErrorMixedContent';
		case 'source_rejected':
			return 'playbackErrorSourceRejected';
		case 'network':
			return 'playbackErrorNetwork';
		case 'decode':
			return 'playbackErrorDecode';
		default:
			return 'playbackErrorUnknown';
	}
}
