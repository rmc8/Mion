import { describe, expect, it } from 'vitest';
import { formatDiagnostics } from './diagnostics-format';

describe('formatDiagnostics', () => {
	it('includes server, client, locale, and recent error entries', () => {
		const text = formatDiagnostics({
			serverVersion: '0.1.12',
			laravelVersion: '0.4',
			url: 'https://mion.example.com/settings',
			locale: 'ja',
			userAgent: 'TestBrowser/1.0',
			errors: [
				{
					at: '2026-12-25T12:00:00.000Z',
					source: 'api',
					code: 'NETWORK_ERROR',
					message: 'HTTP 502'
				}
			]
		});
		expect(text).toContain('Mion: 0.1.12');
		expect(text).toContain('Locale: ja');
		expect(text).toContain('- 2026-12-25T12:00:00.000Z api [NETWORK_ERROR]: HTTP 502');
	});
});
