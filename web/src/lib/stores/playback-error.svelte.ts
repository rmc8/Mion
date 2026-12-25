import type { Episode } from '$lib/api/client.svelte';
import { classifyPlaybackError, type PlaybackErrorKind } from '$lib/playback-error';
import { recordDiagnosticError } from '$lib/diagnostics.svelte';

export interface PlaybackErrorState {
	episode: Episode;
	kind: PlaybackErrorKind;
	url: string;
	position: number;
}

export const playbackError = $state<{ current: PlaybackErrorState | null }>({ current: null });

export function reportPlaybackError(
	episode: Episode,
	position: number,
	url: string,
	mediaErrorCode: number | null | undefined,
	errorName: string | null
): PlaybackErrorKind {
	const kind = classifyPlaybackError({
		url,
		pageUrl: typeof window !== 'undefined' ? window.location.href : '',
		mediaErrorCode,
		errorName
	});
	playbackError.current = { episode, kind, url, position };
	recordDiagnosticError({
		source: 'playback',
		code: kind,
		message: `${episode.title}: ${url}`
	});
	return kind;
}

export function clearPlaybackError(): void {
	playbackError.current = null;
}
