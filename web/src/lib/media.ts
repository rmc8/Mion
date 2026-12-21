export function isVideoMediaType(mediaType: string | null | undefined): boolean {
	return (mediaType ?? '').trim().toLowerCase().startsWith('video/');
}

export function isYoutubeMediaType(mediaType: string | null | undefined): boolean {
	return (mediaType ?? '').trim().toLowerCase() === 'video/youtube';
}
