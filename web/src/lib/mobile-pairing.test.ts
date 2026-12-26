import { describe, expect, it } from 'vitest';
import { buildMobilePairingUrl, createQrDataUrl, pairingServerUrl } from './mobile-pairing';

describe('mobile-pairing', () => {
	it('builds a mion://pair payload with encoded url and key', () => {
		expect(buildMobilePairingUrl('https://mion.example.com/', 'mion_secret')).toBe(
			'mion://pair?url=https%3A%2F%2Fmion.example.com&api_key=mion_secret'
		);
	});

	it('includes a one-time pairing code when available', () => {
		expect(buildMobilePairingUrl('https://mion.example.com/', 'mion_secret', 'mion_pair_abc')).toBe(
			'mion://pair?url=https%3A%2F%2Fmion.example.com&api_key=mion_secret&code=mion_pair_abc'
		);
	});

	it('resolves the server url for root and subpath deployments', () => {
		expect(pairingServerUrl('https://mion.example.com/', '')).toBe('https://mion.example.com');
		expect(pairingServerUrl('https://mion.example.com', '/podcast/')).toBe(
			'https://mion.example.com/podcast'
		);
	});

	it('renders a QR code as an SVG data URL', () => {
		const dataUrl = createQrDataUrl('mion://pair?url=https%3A%2F%2Fmion.example.com&api_key=abc');
		expect(dataUrl.startsWith('data:image/svg+xml;charset=utf-8,')).toBe(true);
		expect(decodeURIComponent(dataUrl)).toContain('<svg');
	});
});
