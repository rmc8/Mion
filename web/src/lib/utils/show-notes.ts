export type ShowNoteSegment =
	| { kind: 'text'; value: string }
	| { kind: 'url'; value: string }
	| { kind: 'timestamp'; value: string; seconds: number };

const TOKEN_PATTERN =
	/(https?:\/\/[^\s<>"')\]]+)|\b(\d{1,2}:\d{2}:\d{2}|\d{1,2}:\d{2})\b/g;

function parseTimestamp(value: string): number | null {
	const parts = value.split(':').map(Number);
	if (parts.some((n) => !Number.isFinite(n) || n < 0)) return null;
	if (parts.length === 2) {
		const [m, s] = parts;
		if (m === undefined || s === undefined || s >= 60) return null;
		return m * 60 + s;
	}
	if (parts.length === 3) {
		const [h, m, s] = parts;
		if (h === undefined || m === undefined || s === undefined || m >= 60 || s >= 60) return null;
		return h * 3600 + m * 60 + s;
	}
	return null;
}

function pushText(segments: ShowNoteSegment[], value: string) {
	if (!value) return;
	const last = segments[segments.length - 1];
	if (last?.kind === 'text') {
		last.value += value;
	} else {
		segments.push({ kind: 'text', value });
	}
}

export function tokenizeShowNotes(text: string): ShowNoteSegment[] {
	const segments: ShowNoteSegment[] = [];
	let cursor = 0;

	for (const match of text.matchAll(TOKEN_PATTERN)) {
		const index = match.index ?? 0;
		if (index > cursor) {
			pushText(segments, text.slice(cursor, index));
		}

		const url = match[1];
		const timestamp = match[2];

		if (url) {
			const trimmed = url.replace(/[.,;:!?]+$/, '');
			segments.push({ kind: 'url', value: trimmed });
			if (trimmed.length < url.length) {
				pushText(segments, url.slice(trimmed.length));
			}
		} else if (timestamp) {
			const seconds = parseTimestamp(timestamp);
			if (seconds !== null) {
				segments.push({ kind: 'timestamp', value: timestamp, seconds });
			} else {
				pushText(segments, timestamp);
			}
		}

		cursor = index + match[0].length;
	}

	if (cursor < text.length) {
		pushText(segments, text.slice(cursor));
	}

	return segments;
}
