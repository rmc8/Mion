export function formatDuration(seconds: number): string {
	if (!Number.isFinite(seconds) || seconds < 0) return '0:00';
	const total = Math.round(seconds);
	const h = Math.floor(total / 3600);
	const m = Math.floor((total % 3600) / 60);
	const s = total % 60;
	if (h > 0) return `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`;
	return `${m}:${String(s).padStart(2, '0')}`;
}

/** Parses "MM:SS", "H:MM:SS", or a plain number of seconds into whole seconds. */
export function parseDurationInput(value: string): number | null {
	const trimmed = value.trim();
	if (!trimmed) return null;
	if (!trimmed.includes(':')) {
		const seconds = Number(trimmed);
		if (!Number.isFinite(seconds) || seconds < 0) return null;
		return Math.floor(seconds);
	}
	const parts = trimmed.split(':');
	if (parts.length < 2 || parts.length > 3) return null;
	let total = 0;
	for (let index = 0; index < parts.length; index += 1) {
		const rawPart = parts[index];
		if (rawPart === undefined) return null;
		const part = rawPart.trim();
		if (!/^\d+$/.test(part)) return null;
		const partSeconds = Number(part);
		if (index > 0 && partSeconds >= 60) return null;
		total = total * 60 + partSeconds;
	}
	return total;
}

export function formatHumanDuration(seconds: number): string {
	if (!Number.isFinite(seconds) || seconds <= 0) return '0s';
	const total = Math.round(seconds);
	if (total < 60) return `${total}s`;
	const d = Math.floor(total / 86400);
	const h = Math.floor((total % 86400) / 3600);
	const m = Math.floor((total % 3600) / 60);
	if (d > 0) return `${d}d ${h}h ${m}m`;
	if (h > 0) return `${h}h ${m}m`;
	return `${m}m`;
}

export function formatBytes(bytes: number): string {
	if (bytes < 1024) return `${bytes} B`;
	if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
	if (bytes < 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
	return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
}

export function formatDate(value: string | null, locale: string): string {
	if (!value) return '';
	const date = new Date(value);
	if (Number.isNaN(date.getTime())) return '';
	return new Intl.DateTimeFormat(locale === 'ja' ? 'ja-JP' : 'en-US', {
		year: 'numeric',
		month: 'short',
		day: 'numeric'
	}).format(date);
}
