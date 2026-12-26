import qrcode from 'qrcode-generator';

/**
 * Builds the `mion://pair` payload that MionMobile's QR scanner consumes.
 *
 * `pairingCode` is a one-time code exchanged for a mobile-scoped API key. `apiKey` is kept as a
 * fallback for MionMobile builds that do not understand `code` yet.
 */
export function buildMobilePairingUrl(serverUrl: string, apiKey: string, pairingCode?: string): string {
	const baseUrl = serverUrl.trim().replace(/\/+$/, '');
	const key = apiKey.trim();
	const code = pairingCode?.trim();
	const codePart = code ? `&code=${encodeURIComponent(code)}` : '';
	return `mion://pair?url=${encodeURIComponent(baseUrl)}&api_key=${encodeURIComponent(key)}${codePart}`;
}

/** Resolves the externally reachable server URL from the web origin and deployment base path. */
export function pairingServerUrl(origin: string, basePath: string): string {
	return `${origin.replace(/\/+$/, '')}${basePath.replace(/\/+$/, '')}`;
}

/** Renders a QR code as an SVG data URL so it can be shown with a plain `<img>` tag. */
export function createQrDataUrl(payload: string): string {
	const qr = qrcode(0, 'M');
	qr.addData(payload);
	qr.make();
	const svg = qr.createSvgTag({ cellSize: 4, margin: 4, scalable: true });
	return `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
}
