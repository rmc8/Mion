export interface DiagnosticErrorEntry {
	at: string;
	source: string;
	message: string;
	code?: string;
}

export function normalizeDiagnosticError(
	entry: Omit<DiagnosticErrorEntry, 'at'> & { at?: string }
): DiagnosticErrorEntry {
	return {
		at: entry.at ?? new Date().toISOString(),
		source: entry.source,
		message: entry.message,
		...(entry.code ? { code: entry.code } : {})
	};
}

export interface DiagnosticsInfo {
	serverVersion: string | null;
	laravelVersion?: string | null;
	url: string;
	locale: string;
	userAgent: string;
	errors: DiagnosticErrorEntry[];
}

export function formatDiagnostics(info: DiagnosticsInfo): string {
	const lines = [
		`Mion: ${info.serverVersion ?? 'unknown'}`,
		...(info.laravelVersion ? [`Laravel: ${info.laravelVersion}`] : []),
		`URL: ${info.url}`,
		`Locale: ${info.locale}`,
		`User-Agent: ${info.userAgent}`,
		`Recent errors: ${info.errors.length}`
	];
	for (const entry of info.errors) {
		const code = entry.code ? ` [${entry.code}]` : '';
		lines.push(`- ${entry.at} ${entry.source}${code}: ${entry.message}`);
	}
	return lines.join('\n');
}
