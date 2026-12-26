export function isVideoMediaType(mediaType: string | null | undefined): boolean {
	return (mediaType ?? '').trim().toLowerCase().startsWith('video/');
}

export function isYtdlpMediaType(mediaType: string | null | undefined): boolean {
	const normalized = (mediaType ?? '').trim().toLowerCase();
	return normalized === 'video/youtube' || normalized === 'video/ytdlp';
}
